//! Épisodes anormaux de la capture, à signaler **une fois** chacun dans le journal (issue #334) :
//! capture en échec, image clé entièrement noire. Décisions pures, horloge passée en paramètre.

use std::time::{Duration, Instant};

/// Sans échec pendant cette durée, l'échec suivant ouvre un nouvel épisode. Une capture qui alterne
/// échecs et succès reste ainsi un seul épisode.
pub const FAILURE_CALM: Duration = Duration::from_secs(10);
/// Durée pendant laquelle l'écran doit rester noir avant d'être signalé : à l'ouverture et pendant
/// une bascule de bureau, une première image vide est normale.
pub const BLACK_GRACE: Duration = Duration::from_secs(1);

/// Épisode d'échecs de capture.
#[derive(Debug, Default)]
pub struct FailureEpisode {
    last: Option<Instant>,
}

impl FailureEpisode {
    /// Un échec ; vrai s'il ouvre un épisode (à signaler).
    pub fn failed(&mut self, now: Instant) -> bool {
        let first = self
            .last
            .is_none_or(|last| now.duration_since(last) >= FAILURE_CALM);
        self.last = Some(now);
        first
    }
}

/// Épisode d'écran noir : ouvert par une image clé noire, fermé par une image qui ne l'est pas.
#[derive(Debug, Default)]
pub struct BlackEpisode {
    since: Option<Instant>,
    reported: bool,
}

impl BlackEpisode {
    /// Une capture réussie. `new` : l'image a changé ; `keyframe` : une image clé est attendue ;
    /// `is_black` n'est évalué que si nécessaire (il parcourt l'image). Vrai si l'épisode est à
    /// signaler maintenant.
    pub fn captured(
        &mut self,
        now: Instant,
        new: bool,
        keyframe: bool,
        is_black: impl Fn() -> bool,
    ) -> bool {
        match self.since {
            None if keyframe && is_black() => self.since = Some(now),
            Some(_) if new && !is_black() => *self = Self::default(),
            _ => {}
        }
        let due = !self.reported
            && self
                .since
                .is_some_and(|since| now.duration_since(since) >= BLACK_GRACE);
        self.reported |= due;
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_seul_signalement_par_episode_d_echecs() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut episode = FailureEpisode::default();
        assert!(episode.failed(at(0)));
        // Échecs en continu ou entrecoupés de succès : même épisode, même au-delà de 10 s.
        for i in 1..40 {
            assert!(!episode.failed(at(i * 500)));
        }
        assert!(episode.failed(at(19_500 + 10_000)));
    }

    #[test]
    fn un_ecran_reste_noir_est_signale_une_fois_puis_rearme_par_une_image() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut episode = BlackEpisode::default();
        // Cas de l'issue : la capture noire est « inchangée » dès la première image.
        assert!(!episode.captured(at(0), false, true, || true));
        assert!(!episode.captured(at(900), false, false, || unreachable!()));
        assert!(episode.captured(at(1000), false, false, || unreachable!()));
        // Nouvelle image clé demandée par un spectateur : toujours le même épisode.
        assert!(!episode.captured(at(5000), true, true, || true));
        // Une image visible le ferme ; le noir suivant en ouvre un autre.
        assert!(!episode.captured(at(6000), true, false, || false));
        assert!(!episode.captured(at(7000), true, true, || true));
        assert!(episode.captured(at(8000), false, false, || unreachable!()));
    }

    #[test]
    fn une_premiere_image_vide_suivie_d_une_vraie_n_est_pas_signalee() {
        let start = Instant::now();
        let mut episode = BlackEpisode::default();
        assert!(!episode.captured(start, false, true, || true));
        let next = start + Duration::from_millis(40);
        assert!(!episode.captured(next, true, false, || false));
        assert!(
            !episode.captured(start + Duration::from_secs(5), false, false, || {
                unreachable!()
            })
        );
    }
}
