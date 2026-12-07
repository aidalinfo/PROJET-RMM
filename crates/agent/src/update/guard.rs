//! Gardien du retour arrière après la bascule, **indépendant du nouveau binaire** (Windows ;
//! décision : `docs/adr/0007-auto-mise-a-jour.md`, « Gardien du retour arrière »).
//!
//! Après la bascule, le nouveau binaire se surveille lui-même ([`super::Updater::reconcile`] :
//! délai de confirmation, [`super::MAX_BOOTS`]). Cela suppose qu'il atteigne notre code. Sous
//! Windows, un binaire qui plante avant `StartServiceCtrlDispatcher`, ou qui ne l'appelle jamais
//! (le SCM abandonne au bout de 30 s, erreur 1053), n'y arrive pas, et les actions de récupération
//! du SCM ne sont pas jouées pour un **échec de démarrage** (événements 7000 / 7009, pas 7031).
//!
//! Le gardien est un second service (`rmm-agent-recovery`) dont le binaire est l'**ancien**
//! agent, lancé avec la seule sous-commande `recover`. L'ancien agent l'enregistre et le démarre
//! au moment de la bascule ; il démarre aussi à chaque démarrage de la machine tant qu'il existe
//! (coupure de courant). Il ne prend aucun argument ni secret : il lit le journal de mise à jour.
//!
//! Règle (un « homme mort » sur le journal) :
//! - pas de journal, ou journal `Staged` : rien n'a basculé, rien à faire ;
//! - journal illisible ou incohérent, ou service qui désigne un binaire inattendu : on ne touche à
//!   rien (jamais d'action d'après un journal douteux) ;
//! - service qui désigne déjà l'ancien binaire : le nouveau s'est remis en arrière lui-même (ou la
//!   bascule n'a jamais eu lieu) ; on s'assure seulement que le service tourne ;
//! - service qui désigne le nouveau binaire : le compteur `boots` du journal est le **seul signe
//!   de vie** du nouveau binaire (il n'avance que s'il atteint `reconcile`). Tant qu'il avance, la
//!   règle interne du nouvel agent s'applique (délai, `MAX_BOOTS`) et le gardien attend. S'il
//!   n'avance plus pendant [`deadline`] (délai de la campagne + [`GRACE`]), le gardien remet
//!   l'ancien binaire et relance le service.
//!
//! [`deadline`] est strictement plus long que le délai interne du nouvel agent (compté depuis le
//! même démarrage) : un nouvel agent vivant mais qui ne se connecte pas se remet en arrière
//! lui-même avant que le gardien n'agisse. Le gardien ne contredit donc ni le délai ni `MAX_BOOTS` :
//! il ne prend la main que lorsque le nouveau binaire ne donne plus aucun signe de vie.
//!
//! Le gardien ne garde aucun état sur disque : après un redémarrage de la machine, il repart de son
//! propre démarrage avec un instantané de `boots`.

use std::io;
use std::time::Duration;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::clamp_rollback_after;
use super::journal::{Journal, JournalError, JournalStore};
use super::switch::{BinarySwitch, CommitRecord};

/// Délai d'attente du SCM pour l'appel à `StartServiceCtrlDispatcher` (`ServicesPipeTimeout`).
pub const SCM_START_TIMEOUT: Duration = Duration::from_secs(30);
/// Plus long délai de relance des actions de récupération du service principal.
pub const MAX_RESTART_DELAY: Duration = Duration::from_secs(60);
/// Marge accordée au-delà du délai de la campagne : démarrage par le SCM (30 s), relance après
/// un échec (60 s au plus), et 30 s de jeu.
pub const GRACE: Duration = Duration::from_secs(120);
/// Pas de la surveillance.
pub const POLL: Duration = Duration::from_secs(2);
/// Tentatives de relance du service principal après une restauration.
pub const RESTART_ATTEMPTS: u32 = 5;
/// Pause entre deux tentatives de relance.
pub const RESTART_RETRY: Duration = Duration::from_secs(10);

/// Délai sans signe de vie du nouveau binaire au-delà duquel le gardien restaure l'ancien.
pub fn deadline(rollback_after: Duration) -> Duration {
    clamp_rollback_after_duration(rollback_after) + GRACE
}

fn clamp_rollback_after_duration(rollback_after: Duration) -> Duration {
    clamp_rollback_after(u32::try_from(rollback_after.as_secs()).unwrap_or(u32::MAX))
}

/// Binaire désigné par le service principal, par rapport à la bascule du journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceImage {
    /// Le nouveau binaire (`record.current`) : bascule en vigueur.
    Current,
    /// L'ancien binaire (`record.previous`) : bascule défaite, ou jamais faite.
    Previous,
    /// Ni l'un ni l'autre : quelqu'un d'autre a changé le service (réinstallation…).
    Other,
}

/// Ce que le gardien demande au système (Windows : gestionnaire de services).
pub trait GuardService: Send + Sync {
    /// Binaire désigné par le service principal.
    fn classify(&self, record: &CommitRecord) -> io::Result<ServiceImage>;
    /// Après la restauration : arrête ce qui tourne encore du nouveau binaire (`record.current`,
    /// gelé avant ou après le SCM), puis démarre le service principal.
    fn restart(&self, record: &CommitRecord) -> io::Result<()>;
    /// Démarre le service principal s'il est arrêté (sans rien arrêter).
    fn ensure_running(&self) -> io::Result<()>;
}

/// Ce que le gardien voit à un instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observation {
    /// Pas de journal, ou journal `Staged` : rien n'a basculé.
    NoUpdate,
    /// Journal illisible ou incohérent : on ne touche à rien.
    Unreadable(String),
    /// Journal momentanément inaccessible (erreur d'entrée-sortie) : on réessaie.
    Unavailable(String),
    /// Bascule journalisée.
    Committed {
        record: CommitRecord,
        boots: u32,
        rollback_after: Duration,
        /// `None` : binaire du service illisible (le gardien agit quand même au délai :
        /// remettre l'ancien binaire est sans effet s'il est déjà en place).
        image: Option<ServiceImage>,
    },
}

/// Décision du gardien.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Le nouveau binaire a encore le temps (ou vient de donner signe de vie).
    Wait,
    /// Rien n'a basculé : le gardien n'a rien à faire.
    Finished,
    /// État douteux : le gardien ne touche à rien.
    LeaveAlone(String),
    /// L'ancien binaire est déjà désigné : s'assurer que le service tourne.
    AlreadyRestored,
    /// Aucun signe de vie dans le délai : remettre l'ancien binaire et relancer.
    Restore(CommitRecord),
}

/// Machine à états du gardien (sans système ni horloge : testable telle quelle).
#[derive(Debug, Clone)]
pub struct Guard {
    last_boots: Option<u32>,
    last_progress: Instant,
}

impl Guard {
    /// Gardien démarré à `now` (le délai court depuis ce démarrage).
    pub fn new(now: Instant) -> Self {
        Self {
            last_boots: None,
            last_progress: now,
        }
    }

    /// Décide d'après ce qui est observé à `now`.
    pub fn observe(&mut self, now: Instant, observation: &Observation) -> Step {
        match observation {
            Observation::NoUpdate => Step::Finished,
            Observation::Unreadable(reason) => Step::LeaveAlone(reason.clone()),
            Observation::Unavailable(_) => Step::Wait,
            Observation::Committed {
                record,
                boots,
                rollback_after,
                image,
            } => {
                if self.last_boots != Some(*boots) {
                    // Premier coup d'œil, ou le nouveau binaire a atteint `reconcile` : signe de
                    // vie, le délai repart.
                    if self.last_boots.is_some() {
                        self.last_progress = now;
                    }
                    self.last_boots = Some(*boots);
                }
                match image {
                    Some(ServiceImage::Previous) => Step::AlreadyRestored,
                    Some(ServiceImage::Other) => Step::LeaveAlone(
                        "le service désigne un binaire étranger à cette mise à jour".into(),
                    ),
                    Some(ServiceImage::Current) | None => {
                        if now.saturating_duration_since(self.last_progress)
                            >= deadline(*rollback_after)
                        {
                            Step::Restore(record.clone())
                        } else {
                            Step::Wait
                        }
                    }
                }
            }
        }
    }
}

/// Lit le journal et le binaire du service.
pub fn observe(
    journal: &JournalStore,
    switch: &dyn BinarySwitch,
    service: &dyn GuardService,
) -> Observation {
    match journal.load_checked(switch) {
        Ok(None | Some(Journal::Staged { .. })) => Observation::NoUpdate,
        Ok(Some(Journal::Committed {
            record,
            rollback_after_secs,
            boots,
            ..
        })) => {
            let image = match service.classify(&record) {
                Ok(image) => Some(image),
                Err(error) => {
                    tracing::warn!(%error, "binaire du service illisible");
                    None
                }
            };
            Observation::Committed {
                record,
                boots,
                rollback_after: Duration::from_secs(u64::from(rollback_after_secs)),
                image,
            }
        }
        Err(error @ JournalError::Io { .. }) => Observation::Unavailable(error.to_string()),
        Err(error) => Observation::Unreadable(error.to_string()),
    }
}

/// Issue de la surveillance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardEnd {
    /// Aucune bascule en cours (confirmée, ou jamais faite) : rien n'a été touché.
    NothingToDo,
    /// La bascule était déjà défaite : service seulement redémarré s'il était arrêté.
    AlreadyRestored,
    /// Ancien binaire remis et service relancé.
    Restored,
    /// État douteux : rien n'a été touché.
    LeftAlone(String),
    /// Restauration impossible : le gardien doit être relancé (sortie en erreur).
    Failed(String),
    /// Arrêt du gardien demandé (arrêt de la machine) : il reprendra au prochain démarrage.
    Interrupted,
}

impl GuardEnd {
    /// Le gardien a fini son travail et peut être désenregistré.
    pub fn is_final(&self) -> bool {
        !matches!(self, Self::Failed(_) | Self::Interrupted)
    }
}

/// Surveille jusqu'à une issue. Ne touche au service que par `switch.restore` (ancien binaire,
/// vérifié par le journal) et `service`.
pub async fn watch(
    journal: &JournalStore,
    switch: &dyn BinarySwitch,
    service: &dyn GuardService,
    shutdown: &CancellationToken,
) -> GuardEnd {
    let mut guard = Guard::new(Instant::now());
    tracing::info!("gardien du retour arrière : surveillance du nouvel agent");
    loop {
        let observation = observe(journal, switch, service);
        match guard.observe(Instant::now(), &observation) {
            Step::Wait => {}
            Step::Finished => {
                tracing::info!("gardien du retour arrière : aucune bascule en cours, rien à faire");
                return GuardEnd::NothingToDo;
            }
            Step::LeaveAlone(reason) => {
                tracing::warn!(%reason, "gardien du retour arrière : état douteux, rien n'est touché");
                return GuardEnd::LeftAlone(reason);
            }
            Step::AlreadyRestored => {
                tracing::info!(
                    "gardien du retour arrière : l'ancien binaire est déjà en place, service relancé s'il est arrêté"
                );
                retry(shutdown, || service.ensure_running()).await;
                return GuardEnd::AlreadyRestored;
            }
            Step::Restore(record) => return restore(switch, service, &record, shutdown).await,
        }
        tokio::select! {
            () = shutdown.cancelled() => return GuardEnd::Interrupted,
            () = tokio::time::sleep(POLL) => {}
        }
    }
}

async fn restore(
    switch: &dyn BinarySwitch,
    service: &dyn GuardService,
    record: &CommitRecord,
    shutdown: &CancellationToken,
) -> GuardEnd {
    tracing::error!(
        current = %record.current.display(),
        previous = %record.previous.display(),
        "le nouvel agent ne donne aucun signe de vie : retour à l'ancien binaire"
    );
    if let Err(error) = super::switch::restore_verified(switch, record) {
        let reason = format!("retour arrière impossible : {error}");
        tracing::error!(%reason, "gardien du retour arrière");
        return GuardEnd::Failed(reason);
    }
    retry(shutdown, || service.restart(record)).await;
    tracing::info!("gardien du retour arrière : ancien binaire remis, service relancé");
    GuardEnd::Restored
}

/// Rejoue `action` jusqu'à son succès, au plus [`RESTART_ATTEMPTS`] fois.
async fn retry(shutdown: &CancellationToken, mut action: impl FnMut() -> io::Result<()>) {
    for attempt in 1..=RESTART_ATTEMPTS {
        match action() {
            Ok(()) => return,
            Err(error) => {
                tracing::warn!(attempt, %error, "relance du service principal impossible");
            }
        }
        if attempt < RESTART_ATTEMPTS {
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep(RESTART_RETRY) => {}
            }
        }
    }
    tracing::error!(
        "service principal non relancé : il redémarrera avec la machine sur l'ancien binaire"
    );
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::update::{MAX_ROLLBACK_AFTER, MIN_ROLLBACK_AFTER};

    fn record() -> CommitRecord {
        CommitRecord {
            current: PathBuf::from(r"C:\Program Files\rmm\rmm-agent-0.3.0.exe"),
            previous: PathBuf::from(r"C:\Program Files\rmm\rmm-agent.exe"),
            previous_sha256: None,
        }
    }

    fn committed(boots: u32, image: Option<ServiceImage>) -> Observation {
        Observation::Committed {
            record: record(),
            boots,
            rollback_after: Duration::from_secs(60),
            image,
        }
    }

    #[test]
    fn le_delai_du_gardien_depasse_celui_du_nouvel_agent_et_le_demarrage_par_le_scm() {
        for secs in [0, 30, 60, 300, 3600, u32::MAX] {
            let internal = clamp_rollback_after(secs);
            let guard = deadline(Duration::from_secs(u64::from(secs)));
            assert!(guard > internal, "{secs} s");
            assert!(guard >= internal + SCM_START_TIMEOUT + MAX_RESTART_DELAY);
        }
        assert_eq!(deadline(Duration::ZERO), MIN_ROLLBACK_AFTER + GRACE);
        assert_eq!(
            deadline(Duration::from_secs(1 << 40)),
            MAX_ROLLBACK_AFTER + GRACE
        );
    }

    #[test]
    fn un_binaire_qui_ne_demarre_jamais_est_remplace_au_delai_exact() {
        let start = Instant::now();
        let mut guard = Guard::new(start);
        let limit = deadline(Duration::from_secs(60));
        let mut now = start;
        while now < start + limit {
            assert_eq!(
                guard.observe(now, &committed(0, Some(ServiceImage::Current))),
                Step::Wait
            );
            now += POLL;
        }
        assert_eq!(
            guard.observe(start + limit, &committed(0, Some(ServiceImage::Current))),
            Step::Restore(record())
        );
    }

    #[test]
    fn chaque_demarrage_du_nouvel_agent_rearme_le_delai() {
        let start = Instant::now();
        let mut guard = Guard::new(start);
        let limit = deadline(Duration::from_secs(60));
        let current = Some(ServiceImage::Current);
        assert_eq!(guard.observe(start, &committed(1, current)), Step::Wait);
        // Le nouvel agent redémarre (boucle de plantages après `reconcile`) juste avant le délai.
        let later = start + limit - POLL;
        assert_eq!(guard.observe(later, &committed(2, current)), Step::Wait);
        assert_eq!(
            guard.observe(start + limit, &committed(2, current)),
            Step::Wait
        );
        assert_eq!(
            guard.observe(later + limit - POLL, &committed(2, current)),
            Step::Wait
        );
        assert_eq!(
            guard.observe(later + limit, &committed(2, current)),
            Step::Restore(record())
        );
    }

    #[test]
    fn le_gardien_ne_touche_a_rien_dans_un_etat_douteux() {
        let start = Instant::now();
        let late = start + Duration::from_secs(24 * 3600);
        let mut guard = Guard::new(start);
        assert_eq!(guard.observe(late, &Observation::NoUpdate), Step::Finished);
        assert!(matches!(
            guard.observe(late, &Observation::Unreadable("altéré".into())),
            Step::LeaveAlone(_)
        ));
        assert!(matches!(
            guard.observe(late, &committed(0, Some(ServiceImage::Other))),
            Step::LeaveAlone(_)
        ));
        assert_eq!(
            guard.observe(late, &Observation::Unavailable("verrou".into())),
            Step::Wait
        );
        assert_eq!(
            guard.observe(late, &committed(5, Some(ServiceImage::Previous))),
            Step::AlreadyRestored
        );
    }

    #[test]
    fn un_binaire_du_service_illisible_n_empeche_pas_le_retour_au_delai() {
        let start = Instant::now();
        let mut guard = Guard::new(start);
        assert_eq!(guard.observe(start, &committed(0, None)), Step::Wait);
        assert_eq!(
            guard.observe(
                start + deadline(Duration::from_secs(60)),
                &committed(0, None)
            ),
            Step::Restore(record())
        );
    }

    #[test]
    fn seules_les_issues_definitives_desenregistrent_le_gardien() {
        assert!(GuardEnd::NothingToDo.is_final());
        assert!(GuardEnd::Restored.is_final());
        assert!(GuardEnd::AlreadyRestored.is_final());
        assert!(GuardEnd::LeftAlone(String::new()).is_final());
        assert!(!GuardEnd::Failed(String::new()).is_final());
        assert!(!GuardEnd::Interrupted.is_final());
    }
}
