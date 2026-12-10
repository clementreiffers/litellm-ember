//! Titre de l'icône de la barre des menus, porté de `src-tauri/src/tray.rs`.
//!
//! Règles (identiques à l'app Tauri) :
//! - erreur sans aucune donnée : `⚠︎ LiteLLM` ;
//! - erreur avec des données déjà affichées : `$x.xx ⚠︎` ;
//! - sinon : `$x.xx`.

use shared::Stats;

/// Titre affiché dans la barre des menus pour l'état courant.
pub fn title_for(stats: &Stats) -> String {
    match (&stats.error, stats.updated_at.is_some()) {
        (Some(_), false) => "⚠︎ LiteLLM".to_string(),
        (Some(_), true) => format!("${:.2} ⚠︎", stats.total_spend),
        _ => format!("${:.2}", stats.total_spend),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_reflects_error_and_freshness() {
        let ok = Stats {
            total_spend: 4.256,
            ..Default::default()
        };
        assert_eq!(title_for(&ok), "$4.26");
        let err_no_data = Stats {
            error: Some("x".into()),
            ..Default::default()
        };
        assert_eq!(title_for(&err_no_data), "⚠︎ LiteLLM");
        let err_stale = Stats {
            error: Some("x".into()),
            updated_at: Some("10:00:00".into()),
            total_spend: 1.0,
            ..Default::default()
        };
        assert_eq!(title_for(&err_stale), "$1.00 ⚠︎");
    }
}
