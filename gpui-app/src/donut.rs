//! Géométrie du donut (piechart) des tokens par modèle, portée de
//! `ui/src/chart.rs` (`Donut`).
//!
//! Logique pure, sans GPUI : les segments sont des angles (début / fin) sur
//! un cercle de rayon 42 dans une boîte 120×120, comme le SVG Tauri
//! (`viewBox 0 0 120 120`, `r=42`, épaisseur 14, rotation -90°). Le rendu
//! (canvas GPUI) est dans `app.rs` ; ce module ne calcule que les angles
//! et les couleurs, testés ici.
//!
//! Règles reprises de l'original :
//! - un segment par modèle, part des TOKENS totaux (pas des $) ;
//! - couleurs `PALETTE` (`chart.rs`), première couleur de chaque dégradé
//!   (les mêmes que `BAR_COLORS` dans `history.rs`) ;
//! - petit écart entre segments : chaque segment est raccourci de 1,5 px
//!   d'arc (`dasharray len - 1.5`), y compris quand un seul modèle
//!   couvre tout le cercle ;
//! - les modèles à 0 token sont exclus ; total nul = aucun segment
//!   (l'anneau de fond reste affiché).

use crate::history::BAR_COLORS;

/// Côté de la boîte du donut (SVG `viewBox 0 0 120 120`).
pub const VIEWBOX: f64 = 120.0;
/// Rayon du cercle des segments (`r=42`).
pub const RADIUS: f64 = 42.0;
/// Épaisseur du trait (`stroke-width=14`).
pub const STROKE_WIDTH: f64 = 14.0;
/// Écart entre segments, en pixels d'arc (`dasharray len - 1.5`).
pub const GAP_PX: f64 = 1.5;

/// Un segment du donut : angles en degrés, 0° = est, croissants dans le
/// sens horaire (axe y vers le bas, comme en SVG), départ à -90° (en haut).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DonutSegment {
    pub start_deg: f64,
    pub end_deg: f64,
    pub color: u32,
}

/// Écart entre segments, en degrés d'angle.
pub fn gap_deg() -> f64 {
    GAP_PX / (2.0 * std::f64::consts::PI * RADIUS) * 360.0
}

/// Total des valeurs (tokens) du donut.
pub fn donut_total(values: &[f64]) -> f64 {
    values.iter().filter(|v| **v > 0.0).sum()
}

/// Segments du donut, dans l'ordre des valeurs : chaque segment couvre sa
/// part du total, raccourcie de l'écart entre segments.
pub fn donut_segments(values: &[f64]) -> Vec<DonutSegment> {
    let total = donut_total(values);
    if total <= 0.0 {
        return Vec::new();
    }
    let gap = gap_deg();
    let mut start = -90.0;
    values
        .iter()
        .filter(|v| **v > 0.0)
        .enumerate()
        .map(|(i, v)| {
            let sweep = v / total * 360.0;
            let segment = DonutSegment {
                start_deg: start,
                end_deg: start + sweep - gap,
                color: BAR_COLORS[i % BAR_COLORS.len()],
            };
            start += sweep;
            segment
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_zero_values_give_no_segment() {
        assert!(donut_segments(&[]).is_empty());
        assert!(donut_segments(&[0.0, 0.0]).is_empty());
        assert_eq!(donut_total(&[0.0, 5.0]), 5.0);
    }

    #[test]
    fn single_value_covers_the_whole_circle_minus_the_gap() {
        let segments = donut_segments(&[100.0]);
        assert_eq!(segments.len(), 1);
        assert!((segments[0].start_deg - -90.0).abs() < 1e-9);
        assert!((segments[0].end_deg - (-90.0 + 360.0 - gap_deg())).abs() < 1e-9);
        assert_eq!(segments[0].color, BAR_COLORS[0]);
    }

    #[test]
    fn segments_are_contiguous_from_the_top() {
        let segments = donut_segments(&[50.0, 50.0]);
        assert_eq!(segments.len(), 2);
        assert!((segments[0].start_deg - -90.0).abs() < 1e-9);
        assert!((segments[0].end_deg - (90.0 - gap_deg())).abs() < 1e-9);
        assert!((segments[1].start_deg - 90.0).abs() < 1e-9);
        assert!((segments[1].end_deg - (270.0 - gap_deg())).abs() < 1e-9);
        assert_eq!(segments[1].color, BAR_COLORS[1]);
    }

    #[test]
    fn zero_values_are_skipped_but_keep_their_colour_index() {
        // Les modèles à 0 token sont exclus du donut (`Donut` Tauri) ;
        // l'index de couleur suit l'ordre des valeurs gardées.
        let segments = donut_segments(&[0.0, 30.0, 0.0, 70.0]);
        assert_eq!(segments.len(), 2);
        assert!((segments[0].end_deg - segments[0].start_deg - (108.0 - gap_deg())).abs() < 1e-9);
        assert!((segments[1].end_deg - segments[1].start_deg - (252.0 - gap_deg())).abs() < 1e-9);
    }

    #[test]
    fn gap_is_one_and_a_half_pixels_of_arc() {
        // 1,5 px sur une circonférence de 2π×42 ≈ 263,9 px.
        let circ = 2.0 * std::f64::consts::PI * RADIUS;
        assert!((gap_deg() - 1.5 / circ * 360.0).abs() < 1e-9);
        assert!(gap_deg() > 2.0 && gap_deg() < 2.1);
    }

    #[test]
    fn colours_cycle_through_the_tauri_palette() {
        let values = vec![1.0; 8];
        let segments = donut_segments(&values);
        assert_eq!(segments.len(), 8);
        for (i, segment) in segments.iter().enumerate() {
            assert_eq!(segment.color, BAR_COLORS[i % BAR_COLORS.len()]);
        }
    }
}
