//! Binaire de **recette** seulement (feature `recette`, jamais dans les binaires livrés) :
//! fabrique un candidat qui réussit sa période d'essai (mode `run`) mais échoue sous le
//! gestionnaire de services, pour prouver le gardien du retour arrière sur une vraie machine
//! (`docs/recette/retour-arriere-scm.md`).
//!
//! En mode `service` uniquement, **avant** `StartServiceCtrlDispatcher`, la variable
//! `RMM_RECETTE_SCM` choisit l'échec :
//! - `exit` : sortie immédiate en erreur (plantage au démarrage) ;
//! - `hang` : attente sans fin (le SCM abandonne au bout de 30 s, erreur 1053).
//!
//! Absente ou autre valeur : le binaire se comporte normalement. Le mode `run` (période d'essai)
//! n'est jamais touché.

/// Variable lue par le binaire de recette.
const RECETTE_ENV: &str = "RMM_RECETTE_SCM";
/// Code de sortie du plantage simulé.
const RECETTE_EXIT_CODE: i32 = 3;

/// Échoue exprès sous le SCM si `RMM_RECETTE_SCM` le demande.
pub fn fail_under_scm() {
    tracing::warn!("binaire de RECETTE (feature « recette ») : ne jamais le déployer");
    let mode = std::env::var(RECETTE_ENV).unwrap_or_default();
    match mode.as_str() {
        "exit" => {
            tracing::error!("recette : sortie en erreur avant StartServiceCtrlDispatcher");
            std::process::exit(RECETTE_EXIT_CODE);
        }
        "hang" => {
            tracing::error!("recette : attente sans fin avant StartServiceCtrlDispatcher");
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }
        _ => tracing::warn!(mode = %mode, "recette : aucun échec demandé, démarrage normal"),
    }
}
