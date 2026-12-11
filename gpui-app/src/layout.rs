//! Logique de mise en page pure (sans dépendance GPUI) : fractions de
//! remplissage des barres et de la barre empilée prompt / completion.
//!
//! Ce module est volontairement séparé de `app.rs` : ce dernier importe
//! `gpui_kit::*` en glob, ce qui met la macro `#[gpui_kit::test]` en
//! portée et détourne le `#[test]` intégré de Rust (limite de récursion
//! atteinte à l'expansion). Ici, `#[test]` est bien celui de Rust.

/// Fraction de remplissage d'une barre (0..1) : 0 quand la valeur est
/// nulle ou qu'il n'y a pas de maximum, au moins 1,5 % quand la valeur
/// est non nulle (barre visible, comme `Bars` dans `ui/src/chart.rs`),
/// jamais plus de 100 %.
pub fn bar_fill_fraction(value: f64, max: f64) -> f32 {
    if max <= 0.0 || value <= 0.0 {
        0.0
    } else {
        (value / max).clamp(0.015, 1.0) as f32
    }
}

/// Fractions prompt / completion de la barre empilée (somme = 1).
pub fn split_fractions(prompt: u64, completion: u64) -> (f32, f32) {
    let total = (prompt + completion).max(1) as f32;
    let prompt_frac = prompt as f32 / total;
    (prompt_frac, 1.0 - prompt_frac)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_fill_fraction_is_zero_without_value_or_max() {
        assert_eq!(bar_fill_fraction(0.0, 10.0), 0.0);
        assert_eq!(bar_fill_fraction(5.0, 0.0), 0.0);
        assert_eq!(bar_fill_fraction(0.0, 0.0), 0.0);
        assert_eq!(bar_fill_fraction(-1.0, 10.0), 0.0);
    }

    #[test]
    fn bar_fill_fraction_scales_to_the_max_and_never_overflows() {
        assert_eq!(bar_fill_fraction(10.0, 10.0), 1.0);
        assert_eq!(bar_fill_fraction(20.0, 10.0), 1.0);
        assert!((bar_fill_fraction(5.0, 10.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn bar_fill_fraction_keeps_small_values_visible() {
        assert_eq!(bar_fill_fraction(0.01, 10.0), 0.015);
    }

    #[test]
    fn split_fractions_sum_to_one() {
        let (prompt, completion) = split_fractions(250_800, 5_681);
        assert!((prompt + completion - 1.0).abs() < 1e-6);
        assert!(prompt > 0.9);
        let (prompt, completion) = split_fractions(0, 0);
        assert_eq!((prompt, completion), (0.0, 1.0));
    }
}
