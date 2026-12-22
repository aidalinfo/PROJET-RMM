//! Quand retenter la duplication DXGI après un échec (GDI en attendant). Sur une machine sans
//! Direct3D utilisable (Server Core sans GPU, issue #334), l'échec est permanent : les tentatives
//! s'espacent tant que la même erreur revient. Tout changement de l'affichage (`K` : zone capturée,
//! géométrie des écrans) ou du bureau d'entrée remet le délai à zéro. Portable, testé sous Linux.

use std::time::{Duration, Instant};

/// Premier délai.
pub const FIRST_DELAY: Duration = Duration::from_secs(5);
/// Délai le plus long : borne la durée passée en GDI après la fin d'un empêchement passager.
pub const MAX_DELAY: Duration = Duration::from_secs(60);

#[derive(Debug)]
struct Failure<K> {
    at: Instant,
    display: K,
    code: u32,
    delay: Duration,
}

/// Suite donnée à un échec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextTry {
    pub delay: Duration,
    /// Première apparition de cette erreur : à journaliser.
    pub first: bool,
}

/// Échecs consécutifs de DXGI.
#[derive(Debug)]
pub struct DxgiRetry<K> {
    failure: Option<Failure<K>>,
}

impl<K> Default for DxgiRetry<K> {
    fn default() -> Self {
        Self { failure: None }
    }
}

impl<K: PartialEq> DxgiRetry<K> {
    /// Vrai si DXGI peut être tenté maintenant sur l'affichage `display`.
    pub fn ready(&mut self, now: Instant, display: &K) -> bool {
        if self.failure.as_ref().is_some_and(|f| f.display != *display) {
            self.failure = None;
        }
        self.failure
            .as_ref()
            .is_none_or(|f| now.duration_since(f.at) >= f.delay)
    }

    /// Échec de code `code` : le délai double si c'est la même erreur que la précédente.
    pub fn failed(&mut self, now: Instant, display: K, code: u32) -> NextTry {
        let repeated = self
            .failure
            .as_ref()
            .filter(|f| f.code == code && f.display == display);
        let next = NextTry {
            delay: repeated.map_or(FIRST_DELAY, |f| (f.delay * 2).min(MAX_DELAY)),
            first: repeated.is_none(),
        };
        self.failure = Some(Failure {
            at: now,
            display,
            code,
            delay: next.delay,
        });
        next
    }

    /// DXGI fonctionne, ou le bureau d'entrée a changé : nouvelle tentative permise aussitôt.
    pub fn reset(&mut self) {
        self.failure = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNSUPPORTED: u32 = 0x887A_0004;

    #[test]
    fn la_meme_erreur_espace_les_tentatives_jusqu_au_plafond() {
        let mut now = Instant::now();
        let mut retry = DxgiRetry::default();
        assert!(retry.ready(now, &1));
        let mut delays = Vec::new();
        for i in 0..6 {
            let next = retry.failed(now, 1, UNSUPPORTED);
            assert_eq!(next.first, i == 0, "journalisé une seule fois");
            delays.push(next.delay.as_secs());
            assert!(!retry.ready(now + next.delay - Duration::from_millis(1), &1));
            now += next.delay;
            assert!(retry.ready(now, &1));
        }
        assert_eq!(delays, [5, 10, 20, 40, 60, 60]);
        // Une autre erreur repart du premier délai.
        let next = retry.failed(now, 1, 0x8007_0005);
        assert_eq!((next.delay, next.first), (FIRST_DELAY, true));
    }

    #[test]
    fn un_changement_d_ecran_ou_de_bureau_permet_une_tentative_immediate() {
        let now = Instant::now();
        let mut retry = DxgiRetry::default();
        for _ in 0..5 {
            retry.failed(now, 1, UNSUPPORTED);
        }
        assert!(!retry.ready(now, &1));
        assert!(retry.ready(now, &2), "autre écran ou autre résolution");
        let next = retry.failed(now, 2, UNSUPPORTED);
        assert_eq!((next.delay, next.first), (FIRST_DELAY, true));
        assert!(!retry.ready(now, &2));
        retry.reset();
        assert!(retry.ready(now, &2), "bascule de bureau");
    }
}
