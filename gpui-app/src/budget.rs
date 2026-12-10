//! Mise en forme des montants et de la jauge de budget, portée de `ui/src/app.rs`.

/// Nombre de tokens, abrégé comme dans le panneau Tauri.
pub fn fmt_tokens(n: u64) -> String {
    match n {
        0..=9_999 => n.to_string(),
        10_000..=999_999 => format!("{:.1} k", n as f64 / 1e3),
        _ => format!("{:.1} M", n as f64 / 1e6),
    }
}

/// Niveau de la projection de budget : vert sous 60 %, orange sous 85 %, rouge au-delà.
pub fn budget_level(pct: f64) -> &'static str {
    if pct < 60.0 {
        "ok"
    } else if pct < 85.0 {
        "warn"
    } else {
        "crit"
    }
}

/// Couleur RGB de la jauge : vert à 0 %, orange à 50 %, rouge dès 100 %.
pub fn budget_color(pct: f64) -> [u8; 3] {
    let pct = pct.clamp(0.0, 100.0);
    let (start, end, progress) = if pct <= 50.0 {
        ([48.0, 209.0, 88.0], [255.0, 159.0, 10.0], pct / 50.0)
    } else {
        (
            [255.0, 159.0, 10.0],
            [255.0, 69.0, 58.0],
            (pct - 50.0) / 50.0,
        )
    };
    std::array::from_fn(|i| (start[i] + (end[i] - start[i]) * progress).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_abbreviated_like_the_tauri_panel() {
        assert_eq!(fmt_tokens(0), "0");
        assert_eq!(fmt_tokens(9_999), "9999");
        assert_eq!(fmt_tokens(10_000), "10.0 k");
        assert_eq!(fmt_tokens(1_234_567), "1.2 M");
    }

    #[test]
    fn budget_level_thresholds() {
        assert_eq!(budget_level(0.0), "ok");
        assert_eq!(budget_level(59.9), "ok");
        assert_eq!(budget_level(60.0), "warn");
        assert_eq!(budget_level(84.9), "warn");
        assert_eq!(budget_level(85.0), "crit");
    }

    #[test]
    fn budget_color_interpolates_through_green_orange_and_red() {
        for (pct, expected) in [
            (0.0, [48, 209, 88]),
            (25.0, [152, 184, 49]),
            (50.0, [255, 159, 10]),
            (75.0, [255, 114, 34]),
            (100.0, [255, 69, 58]),
        ] {
            assert_eq!(budget_color(pct), expected, "budget consommé : {pct} %");
        }
    }

    #[test]
    fn budget_color_clamps_negative_spending_and_overruns() {
        assert_eq!(budget_color(-25.0), budget_color(0.0));
        assert_eq!(budget_color(120.0), budget_color(100.0));
    }
}
