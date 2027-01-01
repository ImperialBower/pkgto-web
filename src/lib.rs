use pkcore::prelude::*;
use serde::Serialize;
use std::str::FromStr;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn main() {
    console_error_panic_hook::set_once();
}

#[derive(Serialize)]
struct MatchupEntry {
    villain_hand: String,
    display: String,
    win_pct: f32,
    loss_pct: f32,
    draw_pct: f32,
}

#[derive(Serialize)]
struct Odds {
    wins: u64,
    losses: u64,
    draws: u64,
    win_pct: f32,
    loss_pct: f32,
    draw_pct: f32,
}

#[derive(Serialize)]
struct GtoResult {
    hero: String,
    villain_range: String,
    /// Every starting hand in the villain range, strongest first, e.g. `AA`, `AKs`.
    villain_hands: Vec<String>,
    villain_combos_all: String,
    villain_combos_blocked: String,
    matchup_count: usize,
    matchups: Vec<MatchupEntry>,
    combined: Odds,
}

#[derive(Serialize)]
struct GtoError {
    error: String,
}

/// Sort key for starting hands: pairs beat non-pairs, then by rank, then suited
/// over offsuit. The hand itself breaks ties, so the order is always the same.
fn strength_key(hand: &Two) -> (bool, Combo, Two) {
    (hand.is_pair(), Combo::from(*hand), *hand)
}

/// Analyze hero vs villain range preflop equity.
///
/// Returns a JSON string of `GtoResult` on success or `GtoError` on failure.
#[wasm_bindgen]
pub fn analyze_gto(hero: &str, villain_range: &str) -> String {
    let hero_two = match Two::from_str(hero) {
        Ok(t) => t,
        Err(e) => {
            return serde_json::to_string(&GtoError {
                error: format!("Invalid hero hand '{hero}': {e}"),
            })
            .unwrap_or_default()
        }
    };

    let combos = match Combos::from_str(villain_range) {
        Ok(c) => c,
        Err(e) => {
            return serde_json::to_string(&GtoError {
                error: format!("Invalid villain range '{villain_range}': {e}"),
            })
            .unwrap_or_default()
        }
    };

    let solver = Versus::new(hero_two, combos);
    let hups = match solver.hups_at_deal() {
        Ok(h) => h,
        Err(e) => {
            return serde_json::to_string(&GtoError {
                error: format!("Failed to compute matchups: {e}"),
            })
            .unwrap_or_default();
        }
    };

    if hups.is_empty() {
        return serde_json::to_string(&GtoError {
            error: "No matchups found. Check that your hand does not overlap the villain range."
                .to_string(),
        })
        .unwrap_or_default();
    }

    let mut ranked: Vec<(&Two, &HUPResult)> = hups.iter().collect();
    ranked.sort_by_key(|(hand, _)| std::cmp::Reverse(strength_key(hand)));

    let matchups: Vec<MatchupEntry> = ranked
        .into_iter()
        .map(|(hand, hup)| MatchupEntry {
            villain_hand: hand.to_string(),
            display: hup.to_string(),
            win_pct: hup.odds.win_percentage(),
            loss_pct: hup.odds.loss_percentage(),
            draw_pct: hup.odds.draw_percentage(),
        })
        .collect();

    let hup_refs: Vec<&HUPResult> = hups.values().collect();
    let combined = Versus::combined_odds_at_deal(&hup_refs);

    let villain_pairs = solver.villain.combo_pairs();
    let mut villain_combos: Vec<&Combo> = villain_pairs.keys().collect();
    villain_combos.sort_by_key(|combo| std::cmp::Reverse((combo.is_pair(), **combo)));

    let result = GtoResult {
        hero: hero.to_string(),
        villain_range: villain_range.to_string(),
        villain_hands: villain_combos.iter().map(ToString::to_string).collect(),
        villain_combos_all: villain_pairs.to_string(),
        villain_combos_blocked: solver.combo_pairs().to_string(),
        matchup_count: matchups.len(),
        matchups,
        combined: Odds {
            wins: combined.wins,
            losses: combined.losses,
            draws: combined.draws,
            win_pct: combined.win_percentage(),
            loss_pct: combined.loss_percentage(),
            draw_pct: combined.draw_percentage(),
        },
    };

    serde_json::to_string(&result).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matchups_run_from_strongest_to_weakest_villain_hand() {
        let json = analyze_gto("7♠ 2♥", "KQs,22+,AKo,AKs,AQs");
        let result: serde_json::Value = serde_json::from_str(&json).unwrap();
        let mut order: Vec<String> = result["matchups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                let hand = Two::from_str(m["villain_hand"].as_str().unwrap()).unwrap();
                Combo::from(hand).to_string()
            })
            .collect();
        order.dedup();

        assert_eq!(
            order,
            [
                "AA", "KK", "QQ", "JJ", "TT", "99", "88", "77", "66", "55", "44", "33", "22",
                "AKs", "AKo", "AQs", "KQs"
            ]
        );
    }

    fn villain_hands(range: &str) -> Vec<String> {
        let result: serde_json::Value =
            serde_json::from_str(&analyze_gto("7♠ 2♥", range)).unwrap();
        serde_json::from_value(result["villain_hands"].clone()).unwrap()
    }

    #[test]
    fn villain_hands_expand_the_range() {
        assert_eq!(villain_hands("K9s-K6s"), ["K9s", "K8s", "K7s", "K6s"]);
        assert_eq!(villain_hands("99-66"), ["99", "88", "77", "66"]);
        assert_eq!(villain_hands("QJs+"), ["AKs", "KQs", "QJs"]);
        assert_eq!(villain_hands("AK,QQ+"), ["AA", "KK", "QQ", "AKs", "AKo"]);
    }
}
