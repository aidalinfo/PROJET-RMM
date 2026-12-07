//! Borne des refus audités (#31). Chaque refus d'autorisation (`authz.denied`, `operator_ip.denied`,
//! `mcp.denied`…) écrit une ligne au journal de l'organisation ; un membre qui boucle sur une route
//! interdite noierait ce journal et gonflerait la base commune.
//!
//! Par (organisation, acteur, action) et par fenêtre de [`WINDOW`] : les [`LIMIT`] premiers refus
//! sont audités tels quels ; au-delà, une seule entrée `audit.denials_throttled` (`phase: start`)
//! signale que les suivants sont comptés sans être écrits, et le premier refus de la fenêtre
//! suivante écrit le compte (`phase: summary`, `suppressed`). Les refus restent des refus : seule
//! leur écriture est bornée. Compteurs en mémoire du processus, perdus au redémarrage (au pire, une
//! fenêtre de plus est écrite en entier).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Durée d'une fenêtre de comptage.
pub const WINDOW: Duration = Duration::from_secs(60);
/// Refus audités tels quels par fenêtre, pour une même clé.
pub const LIMIT: u32 = 10;
/// Clés suivies au plus : au-delà, les fenêtres échues sont oubliées ; si toutes sont actives, une
/// clé nouvelle est auditée sans être suivie (la mémoire reste bornée).
const MAX_KEYS: usize = 10_000;

/// Ce qu'il faut écrire pour un refus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    /// Écrire le refus lui-même.
    pub record: bool,
    /// Écrire l'entrée qui annonce que les refus suivants de la fenêtre sont comptés, pas écrits.
    pub throttle_started: bool,
    /// Refus comptés sans être écrits pendant la fenêtre précédente de cette clé, à écrire en
    /// synthèse (0 : rien à écrire).
    pub suppressed_before: u64,
}

#[derive(Debug, Clone, Copy)]
struct Window {
    started: Instant,
    seen: u64,
}

impl Window {
    fn suppressed(&self) -> u64 {
        self.seen.saturating_sub(u64::from(LIMIT))
    }
}

/// Compteurs de refus par (organisation, acteur, action).
#[derive(Debug, Default)]
pub struct DenialThrottle {
    windows: Mutex<HashMap<(String, String, &'static str), Window>>,
}

impl DenialThrottle {
    /// Compte un refus à l'instant `now` et dit ce qu'il faut en écrire.
    pub fn check(&self, org: &str, actor: &str, action: &'static str, now: Instant) -> Decision {
        let Ok(mut windows) = self.windows.lock() else {
            // Verrou empoisonné (panique ailleurs) : on audite, sans borne plutôt que sans trace.
            return Decision {
                record: true,
                throttle_started: false,
                suppressed_before: 0,
            };
        };
        let key = (org.to_owned(), actor.to_owned(), action);
        let expired = |w: &Window| now.saturating_duration_since(w.started) >= WINDOW;
        if !windows.contains_key(&key) && windows.len() >= MAX_KEYS {
            windows.retain(|_, w| !expired(w));
            if windows.len() >= MAX_KEYS {
                return Decision {
                    record: true,
                    throttle_started: false,
                    suppressed_before: 0,
                };
            }
        }
        let window = windows.entry(key).or_insert(Window {
            started: now,
            seen: 0,
        });
        let mut suppressed_before = 0;
        if expired(window) {
            suppressed_before = window.suppressed();
            *window = Window {
                started: now,
                seen: 0,
            };
        }
        window.seen += 1;
        Decision {
            record: window.seen <= u64::from(LIMIT),
            throttle_started: window.seen == u64::from(LIMIT) + 1,
            suppressed_before,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn au_dela_de_la_limite_les_refus_sont_comptes_pas_ecrits() {
        let throttle = DenialThrottle::default();
        let t0 = Instant::now();
        let decisions: Vec<Decision> = (0..1_000)
            .map(|_| throttle.check("org", "usr", "authz.denied", t0))
            .collect();
        assert_eq!(
            decisions.iter().filter(|d| d.record).count(),
            LIMIT as usize
        );
        assert_eq!(decisions.iter().filter(|d| d.throttle_started).count(), 1);
        assert!(decisions.iter().all(|d| d.suppressed_before == 0));

        // Un autre acteur, une autre action ou une autre organisation ont leur propre compte.
        assert!(throttle.check("org", "autre", "authz.denied", t0).record);
        assert!(
            throttle
                .check("org", "usr", "operator_ip.denied", t0)
                .record
        );
        assert!(throttle.check("org-b", "usr", "authz.denied", t0).record);

        // Fenêtre suivante : le compte de la précédente est rendu, l'écriture reprend.
        let next = throttle.check("org", "usr", "authz.denied", t0 + WINDOW);
        assert!(next.record);
        assert_eq!(next.suppressed_before, 1_000 - u64::from(LIMIT));
        let again = throttle.check("org", "usr", "authz.denied", t0 + WINDOW);
        assert_eq!(again.suppressed_before, 0);
    }

    #[test]
    fn la_memoire_reste_bornee() {
        let throttle = DenialThrottle::default();
        let t0 = Instant::now();
        for i in 0..MAX_KEYS + 100 {
            assert!(
                throttle
                    .check("org", &format!("usr-{i}"), "authz.denied", t0)
                    .record
            );
        }
        assert!(throttle.windows.lock().map(|w| w.len()).unwrap_or(0) <= MAX_KEYS);
        // Fenêtres échues : oubliées pour faire place aux nouvelles clés.
        throttle.check("org", "nouveau", "authz.denied", t0 + WINDOW);
        assert!(throttle.windows.lock().map(|w| w.len()).unwrap_or(0) <= 1);
    }
}
