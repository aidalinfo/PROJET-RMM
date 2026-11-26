//! Repli exponentiel plafonné, avec gigue réelle.
//!
//! Après un redémarrage du serveur, tout le parc perd sa connexion au même instant. Sans gigue, les
//! agents reviendraient en rafales synchronisées (P6 : 100 agents ne doivent pas effondrer le
//! serveur). Chaque délai est tiré uniformément dans `[plancher, plafond courant]`, où le plafond
//! double à chaque échec jusqu'au maximum configuré, et le plancher vaut la moitié du délai initial
//! (pas de rafale de tentatives quasi immédiates).

use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Backoff {
    initial: Duration,
    max: Duration,
    attempt: u32,
}

impl Backoff {
    pub fn new(initial: Duration, max: Duration) -> Self {
        Self {
            initial,
            max: max.max(initial),
            attempt: 0,
        }
    }

    /// Repart du délai initial (après une connexion réussie).
    pub fn reset(&mut self) {
        self.attempt = 0;
    }

    /// Plafond du prochain délai, sans gigue.
    pub fn ceiling(&self) -> Duration {
        let factor = 1u32 << self.attempt.min(20);
        self.initial.saturating_mul(factor).min(self.max)
    }

    /// Délai avant la prochaine tentative.
    pub fn next_delay(&mut self) -> Duration {
        let ceiling = self.ceiling();
        self.attempt = self.attempt.saturating_add(1);
        let floor = (self.initial / 2).min(ceiling);
        floor + jitter(ceiling - floor)
    }
}

/// Durée uniforme dans `[0, span]`, tirée de l'aléa du système. Si l'aléa est indisponible (cas
/// théorique), on rend `span` : le repli reste borné, seule la gigue est perdue.
fn jitter(span: Duration) -> Duration {
    let span_ms = u64::try_from(span.as_millis()).unwrap_or(u64::MAX);
    if span_ms == 0 {
        return Duration::ZERO;
    }
    let mut bytes = [0u8; 8];
    match getrandom::fill(&mut bytes) {
        Ok(()) => Duration::from_millis(u64::from_le_bytes(bytes) % (span_ms + 1)),
        Err(error) => {
            tracing::warn!(%error, "aléa indisponible : repli sans gigue");
            span
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_plafond_double_puis_se_bloque_au_maximum() {
        let mut backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(30));
        let mut ceilings = Vec::new();
        for _ in 0..8 {
            ceilings.push(backoff.ceiling().as_secs());
            backoff.next_delay();
        }
        assert_eq!(ceilings, vec![1, 2, 4, 8, 16, 30, 30, 30]);
        backoff.reset();
        assert_eq!(backoff.ceiling(), Duration::from_secs(1));
    }

    #[test]
    fn chaque_delai_reste_entre_le_plancher_et_le_plafond() {
        let mut backoff = Backoff::new(Duration::from_millis(1000), Duration::from_millis(30_000));
        for _ in 0..200 {
            let ceiling = backoff.ceiling();
            let delay = backoff.next_delay();
            assert!(delay >= Duration::from_millis(500), "{delay:?}");
            assert!(delay <= ceiling, "{delay:?} > {ceiling:?}");
        }
    }

    #[test]
    fn la_gigue_disperse_vraiment_les_delais() {
        // 100 agents qui reviennent ensemble ne doivent pas tirer le même délai.
        let delays: std::collections::HashSet<u128> = (0..100)
            .map(|_| {
                let mut backoff =
                    Backoff::new(Duration::from_millis(1000), Duration::from_millis(30_000));
                backoff.next_delay().as_millis()
            })
            .collect();
        assert!(
            delays.len() > 50,
            "seulement {} délais distincts",
            delays.len()
        );
    }

    #[test]
    fn de_tres_nombreux_echecs_ne_debordent_pas() {
        let mut backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(60));
        for _ in 0..10_000 {
            assert!(backoff.next_delay() <= Duration::from_secs(60));
        }
    }
}
