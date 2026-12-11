//! Calendrier façon GitHub et graphiques de l'onglet Historique, portés
//! de `ui/src/history.rs`, `ui/src/details.rs` (`WeekTab`) et
//! `ui/src/chart.rs` (`Columns`).
//!
//! Logique pure, sans GPUI : les couleurs, la disposition des cases, la
//! comparaison avec la veille et les hauteurs de colonnes sont testées ici ;
//! le rendu (simples `div` colorés) est dans `app.rs`.
//!
//! Règles reprises de l'original :
//! - intensité d'une case : dépense inconnue, puis zéro, puis quatre quarts
//!   du maximum connu (`ui/src/history.rs`, `intensity`) ;
//! - couleurs des niveaux : `ui/style.css` (`.level-0` à `.level-4`) ;
//! - disposition : 30 jours, décalés par le jour de semaine du premier jour
//!   (lundi = 0), remplis par colonnes de 7 jours ;
//! - comparaison : aujourd'hui vs hier, variation en % seulement si hier
//!   est strictement positif (`WeekTab`) ;
//! - projection : déjà calculée par le client (`WeekDetails::projection`).

use chrono::{Datelike, NaiveDate};
use shared::{DayCost, HistoryDay};

/// Couleurs des niveaux d'intensité, reprises de `ui/style.css`.
/// Index 0 à 4, plus la couleur « inconnue ».
pub const LEVEL_COLORS: [u32; 5] = [0x30303c, 0x493873, 0x7251a8, 0x9873dc, 0xc4a4ff];
pub const UNKNOWN_COLOR: u32 = 0x1c1c24;

/// Couleurs des colonnes de l'évolution sur la période : gris pour les jours
/// passés, violet pour aujourd'hui (comme `Columns` dans `ui/src/chart.rs`).
pub const COLUMN_COLOR: u32 = 0x7d7da6;
pub const COLUMN_TODAY_COLOR: u32 = 0x7c5cff;

/// Couleurs des barres de l'onglet Consommation (palette de
/// `ui/src/chart.rs`, première couleur de chaque dégradé).
pub const BAR_COLORS: [u32; 6] = [0x7c5cff, 0x00c2a8, 0xff7a59, 0x2f9bff, 0xffc531, 0xff4d8d];

/// Couleurs de la répartition prompt / completion (`TokenSplit`).
pub const PROMPT_COLOR: u32 = 0x7c5cff;
pub const COMPLETION_COLOR: u32 = 0x00c2a8;

/// Niveau d'intensité d'une case (0 à 4), ou `None` si la dépense est
/// inconnue. Identique à `intensity()` dans `ui/src/history.rs`.
pub fn intensity(spend: Option<f64>, max: f64) -> Option<u8> {
    match spend {
        None => None,
        Some(v) if v <= 0.0 || max <= 0.0 => Some(0),
        Some(v) if v <= max * 0.25 => Some(1),
        Some(v) if v <= max * 0.5 => Some(2),
        Some(v) if v <= max * 0.75 => Some(3),
        Some(_) => Some(4),
    }
}

/// Couleur d'une case selon sa dépense et le maximum connu.
pub fn cell_color(spend: Option<f64>, max: f64) -> u32 {
    match intensity(spend, max) {
        None => UNKNOWN_COLOR,
        Some(level) => LEVEL_COLORS[level as usize],
    }
}

/// Jour de semaine du premier jour du calendrier (lundi = 0), calculé
/// depuis la date elle-même. L'original recevait `first_weekday` du backend
/// local ; le client GPUI ne le fournit pas, la date suffit.
pub fn weekday_offset(first_date: &str) -> usize {
    NaiveDate::parse_from_str(first_date, "%Y-%m-%d")
        .map(|d| d.weekday().num_days_from_monday() as usize)
        .unwrap_or(0)
}

/// Disposition des cases dans la grille : une entrée par emplacement,
/// `Some(index)` pour un jour, `None` pour le remplissage avant le premier
/// jour et après le dernier. La grille se lit par colonnes de 7 jours
/// (lundi en haut), comme dans `cells()` de `ui/src/history.rs`.
pub fn calendar_cells(day_count: usize, offset: usize) -> Vec<Option<usize>> {
    let size = (offset + day_count).div_ceil(7) * 7;
    (0..size)
        .map(|i| i.checked_sub(offset).filter(|i| *i < day_count))
        .collect()
}

/// Libellé d'un jour du calendrier, comme `label()` dans
/// `ui/src/history.rs`.
pub fn day_label(date: &str, spend: Option<f64>, today: bool) -> String {
    let amount = spend
        .map(|v| format!("${v:.2}"))
        .unwrap_or_else(|| "dépense inconnue".into());
    format!(
        "{date} : {amount}{}",
        if today { " · en cours" } else { "" }
    )
}

/// Total dépensé sur les jours connus du calendrier.
pub fn calendar_total(days: &[HistoryDay]) -> f64 {
    days.iter().filter_map(|d| d.spend).sum()
}

/// Comparaison aujourd'hui / hier pour la semaine en cours :
/// (dépense d'aujourd'hui, dépense d'hier, variation en %).
/// La variation n'est calculée que si hier est strictement positif,
/// comme dans `WeekTab` (`ui/src/details.rs`).
pub fn today_vs_yesterday(days: &[DayCost]) -> (f64, Option<f64>, Option<f64>) {
    let today = days.last().map(|d| d.spend).unwrap_or(0.0);
    let yesterday = days
        .len()
        .checked_sub(2)
        .and_then(|i| days.get(i))
        .map(|d| d.spend);
    let delta = yesterday
        .filter(|y| *y > 0.0)
        .map(|y| (today - y) / y * 100.0);
    (today, yesterday, delta)
}

/// Hauteur d'une colonne de l'évolution sur la période, en % du maximum
/// (minimum 3 % pour une valeur strictement positive, comme `Columns`
/// dans `ui/src/chart.rs`).
pub fn column_height_pct(value: f64, max: f64) -> f64 {
    if max <= 0.0 {
        return 0.0;
    }
    (value / max * 100.0).max(if value > 0.0 { 3.0 } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(date: &str, spend: Option<f64>) -> HistoryDay {
        HistoryDay {
            date: date.into(),
            spend,
        }
    }

    #[test]
    fn intensity_distinguishes_missing_zero_and_quarters() {
        assert_eq!(intensity(None, 4.0), None);
        assert_eq!(intensity(Some(0.0), 4.0), Some(0));
        assert_eq!(intensity(Some(0.0), 0.0), Some(0));
        assert_eq!(intensity(Some(1.0), 4.0), Some(1));
        assert_eq!(intensity(Some(2.0), 4.0), Some(2));
        assert_eq!(intensity(Some(3.0), 4.0), Some(3));
        assert_eq!(intensity(Some(4.0), 4.0), Some(4));
        assert_eq!(intensity(Some(5.0), 4.0), Some(4));
    }

    #[test]
    fn cell_colors_match_the_tauri_stylesheet() {
        assert_eq!(cell_color(None, 4.0), UNKNOWN_COLOR);
        assert_eq!(cell_color(Some(0.0), 4.0), 0x30303c);
        assert_eq!(cell_color(Some(1.0), 4.0), 0x493873);
        assert_eq!(cell_color(Some(2.0), 4.0), 0x7251a8);
        assert_eq!(cell_color(Some(3.0), 4.0), 0x9873dc);
        assert_eq!(cell_color(Some(4.0), 4.0), 0xc4a4ff);
    }

    #[test]
    fn layout_keeps_thirty_days_and_only_pads_the_edges() {
        for offset in 0..7 {
            let cells = calendar_cells(30, offset);
            assert_eq!(cells.len() % 7, 0);
            assert_eq!(cells.iter().flatten().count(), 30);
            assert!(cells[..offset].iter().all(Option::is_none));
            assert_eq!(cells[offset], Some(0));
            assert_eq!(cells[offset + 29], Some(29));
        }
        assert_eq!(calendar_cells(0, 3), vec![None; 7]);
    }

    #[test]
    fn weekday_offset_counts_from_monday() {
        // 2026-12-11 est un vendredi.
        assert_eq!(weekday_offset("2026-12-11"), 4);
        assert_eq!(weekday_offset("2026-12-07"), 0);
        assert_eq!(weekday_offset("2026-12-13"), 6);
        assert_eq!(weekday_offset("pas-une-date"), 0);
    }

    #[test]
    fn labels_distinguish_missing_zero_and_current_day() {
        assert_eq!(
            day_label("2026-10-13", None, true),
            "2026-10-13 : dépense inconnue · en cours"
        );
        assert_eq!(
            day_label("2026-10-13", Some(0.0), false),
            "2026-10-13 : $0.00"
        );
        assert_eq!(
            day_label("2026-10-13", Some(4.26), false),
            "2026-10-13 : $4.26"
        );
    }

    #[test]
    fn calendar_total_sums_known_days_only() {
        let days = vec![
            day("2026-12-09", Some(1.0)),
            day("2026-12-10", None),
            day("2026-12-11", Some(2.5)),
        ];
        assert_eq!(calendar_total(&days), 3.5);
    }

    fn costs(values: &[f64]) -> Vec<DayCost> {
        values
            .iter()
            .enumerate()
            .map(|(i, spend)| DayCost {
                date: format!("2026-12-{:02}", i + 1),
                spend: *spend,
            })
            .collect()
    }

    #[test]
    fn yesterday_comparison_needs_a_positive_yesterday() {
        assert_eq!(
            today_vs_yesterday(&costs(&[2.0, 4.0])),
            (4.0, Some(2.0), Some(100.0))
        );
        assert_eq!(
            today_vs_yesterday(&costs(&[4.0, 2.0])),
            (2.0, Some(4.0), Some(-50.0))
        );
        assert_eq!(
            today_vs_yesterday(&costs(&[0.0, 3.0])),
            (3.0, Some(0.0), None)
        );
        assert_eq!(today_vs_yesterday(&costs(&[3.0])), (3.0, None, None));
        assert_eq!(today_vs_yesterday(&[]), (0.0, None, None));
    }

    #[test]
    fn column_heights_keep_small_positive_values_visible() {
        assert_eq!(column_height_pct(0.0, 10.0), 0.0);
        assert_eq!(column_height_pct(0.1, 10.0), 3.0);
        assert_eq!(column_height_pct(5.0, 10.0), 50.0);
        assert_eq!(column_height_pct(10.0, 10.0), 100.0);
        assert_eq!(column_height_pct(5.0, 0.0), 0.0);
    }
}
