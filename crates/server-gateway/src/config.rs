//! Réglages de la passerelle. Les valeurs par défaut tiennent la cible de 100 agents (P1, P6).

use std::time::Duration;

/// Réglage invalide.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("{name} invalide : {reason}")]
    Invalid {
        name: &'static str,
        reason: &'static str,
    },
}

/// Réglages de la passerelle des agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatewayConfig {
    /// Intervalle des `Ping` envoyés par le serveur ; annoncé à l'agent dans `ServerAuth`.
    pub heartbeat: Duration,
    /// Nombre d'intervalles sans aucune trame de l'agent avant de tenir la connexion pour morte.
    pub missed_heartbeats: u32,
    /// Délai maximal de TLS, de l'ouverture WebSocket et de la poignée de main applicative réunis.
    pub handshake_timeout: Duration,
    /// Délai de chaque étape d'un pair encore anonyme : TLS, en-tête HTTP et ouverture WebSocket
    /// réunis, puis chaque trame de la poignée de main. Une connexion muette est fermée au bout de
    /// ce délai (#3).
    pub preauth_timeout: Duration,
    /// Connexions pas encore admises (TLS, en-tête, poignée de main) tenues en même temps ; au-delà,
    /// une nouvelle connexion TCP est fermée tout de suite, sans tâche ni lecture (#3).
    pub max_pending_connections: usize,
    /// Vérifications de signature et admissions en base menées en parallèle ; les suivantes
    /// attendent (P6 : pas d'effondrement quand tout le parc revient en même temps). Seul un pair
    /// qui a déjà envoyé `AgentHello` et `AgentAuth` en prend une : un pair muet n'en retient pas.
    pub max_concurrent_handshakes: usize,
    /// Ordres en attente d'écriture par session ; au-delà, l'envoi échoue au lieu de grossir sans fin.
    pub outgoing_queue: usize,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self {
            heartbeat: Duration::from_secs(30),
            missed_heartbeats: 3,
            handshake_timeout: Duration::from_secs(15),
            preauth_timeout: Duration::from_secs(5),
            max_pending_connections: 1024,
            max_concurrent_handshakes: 32,
            outgoing_queue: 1024,
        }
    }
}

impl GatewayConfig {
    /// Vérifie la cohérence des réglages.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let secs = self.heartbeat.as_secs();
        if self.heartbeat.subsec_nanos() != 0 || !(1..=3600).contains(&secs) {
            return Err(ConfigError::Invalid {
                name: "heartbeat",
                reason: "nombre entier de secondes, de 1 à 3600",
            });
        }
        if !(2..=20).contains(&self.missed_heartbeats) {
            return Err(ConfigError::Invalid {
                name: "missed_heartbeats",
                reason: "de 2 à 20",
            });
        }
        if self.handshake_timeout.is_zero() || self.handshake_timeout > Duration::from_secs(300) {
            return Err(ConfigError::Invalid {
                name: "handshake_timeout",
                reason: "de 1 ms à 300 s",
            });
        }
        if self.preauth_timeout.is_zero() || self.preauth_timeout > Duration::from_secs(300) {
            return Err(ConfigError::Invalid {
                name: "preauth_timeout",
                reason: "de 1 ms à 300 s",
            });
        }
        if !(1..=65_536).contains(&self.max_pending_connections) {
            return Err(ConfigError::Invalid {
                name: "max_pending_connections",
                reason: "de 1 à 65536",
            });
        }
        if !(1..=4096).contains(&self.max_concurrent_handshakes) {
            return Err(ConfigError::Invalid {
                name: "max_concurrent_handshakes",
                reason: "de 1 à 4096",
            });
        }
        if !(1..=65_536).contains(&self.outgoing_queue) {
            return Err(ConfigError::Invalid {
                name: "outgoing_queue",
                reason: "de 1 à 65536",
            });
        }
        Ok(())
    }

    /// Intervalle annoncé à l'agent, en secondes.
    pub(crate) fn heartbeat_secs(&self) -> u32 {
        u32::try_from(self.heartbeat.as_secs()).unwrap_or(u32::MAX)
    }

    /// Délai d'une étape d'un pair anonyme, jamais plus long que celui de toute la poignée de main.
    pub(crate) fn step_timeout(&self) -> Duration {
        self.preauth_timeout.min(self.handshake_timeout)
    }

    /// Silence au-delà duquel la connexion est tenue pour morte.
    pub(crate) fn dead_after(&self) -> Duration {
        self.heartbeat.saturating_mul(self.missed_heartbeats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_valeurs_par_defaut_sont_valides() {
        let config = GatewayConfig::default();
        assert_eq!(config.validate(), Ok(()));
        assert_eq!(config.heartbeat_secs(), 30);
        assert_eq!(config.dead_after(), Duration::from_secs(90));
    }

    #[test]
    fn les_reglages_incoherents_sont_refuses() {
        let base = GatewayConfig::default();
        let cases = [
            GatewayConfig {
                heartbeat: Duration::from_millis(1500),
                ..base
            },
            GatewayConfig {
                heartbeat: Duration::ZERO,
                ..base
            },
            GatewayConfig {
                missed_heartbeats: 1,
                ..base
            },
            GatewayConfig {
                handshake_timeout: Duration::ZERO,
                ..base
            },
            GatewayConfig {
                max_concurrent_handshakes: 0,
                ..base
            },
            GatewayConfig {
                preauth_timeout: Duration::ZERO,
                ..base
            },
            GatewayConfig {
                preauth_timeout: Duration::from_secs(301),
                ..base
            },
            GatewayConfig {
                max_pending_connections: 0,
                ..base
            },
            GatewayConfig {
                outgoing_queue: 0,
                ..base
            },
        ];
        for case in cases {
            assert!(case.validate().is_err(), "{case:?}");
        }
    }
}
