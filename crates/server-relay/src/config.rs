//! Réglages du relais.

use std::time::Duration;

/// Chemin de la jambe agent sur l'écouteur agents (à côté de `/agent`).
pub const AGENT_LEG_PATH: &str = "/relay";

/// Sous-protocole WebSocket de la jambe spectateur (navigateur).
pub const VIEWER_SUBPROTOCOL: &str = "rmm.relay.v1";

/// Réglage invalide.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{name} invalide : {reason}")]
pub struct ConfigError {
    pub name: &'static str,
    pub reason: &'static str,
}

/// Réglages du relais.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayConfig {
    /// URL de la jambe agent envoyée dans `RelayOpen`. Un chemin seul (`/relay`, le défaut) est
    /// résolu par l'agent contre l'adresse de son canal de contrôle (même hôte, même port) : la
    /// jambe agent est servie par l'écouteur agents lui-même. Une URL `wss://…` absolue sert
    /// seulement si le plan agent est publié sous un autre nom que celui du canal de contrôle.
    pub agent_leg_url: String,
    /// Durée de validité d'un jeton de jambe.
    pub token_ttl: Duration,
    /// Délai de la première trame (`RelayHello`) d'une jambe.
    pub hello_timeout: Duration,
    /// Délai accordé à l'agent pour rejoindre une session ouverte.
    pub agent_attach_timeout: Duration,
    /// Une session sans aucun spectateur depuis ce délai est fermée.
    pub viewer_grace: Duration,
    /// Sessions ouvertes en même temps, toutes organisations confondues.
    pub max_sessions: usize,
    /// Sessions ouvertes en même temps par une même organisation (toutes natures confondues) : une
    /// organisation ne peut pas épuiser à elle seule le relais des autres.
    pub max_sessions_per_org: usize,
    /// Spectateurs simultanés d'une même session.
    pub max_viewers: usize,
    /// Débit entrant d'une jambe spectateur (frappes, redimensionnements), en octets par seconde.
    pub viewer_bytes_per_sec: u32,
    /// Trames entrantes d'une jambe spectateur, par seconde.
    pub viewer_frames_per_sec: u32,
    /// Débit entrant de la jambe agent (sortie du terminal), en octets par seconde.
    pub agent_bytes_per_sec: u32,
    /// Trames du flux de l'agent gardées pour un spectateur lent ; au-delà, ce spectateur est
    /// déconnecté (il peut revenir) plutôt que de ralentir les autres.
    pub viewer_backlog: usize,
    /// Débit entrant d'un **transfert de fichiers** (jambe spectateur pour un envoi vers le poste,
    /// jambe agent pour une récupération), en octets par seconde : bien plus haut que celui d'un
    /// terminal, mais borné (ADR 0008).
    pub transfer_bytes_per_sec: u32,
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            agent_leg_url: AGENT_LEG_PATH.to_owned(),
            token_ttl: Duration::from_secs(60),
            hello_timeout: Duration::from_secs(10),
            agent_attach_timeout: Duration::from_secs(30),
            viewer_grace: Duration::from_secs(60),
            max_sessions: 256,
            max_sessions_per_org: 32,
            max_viewers: 8,
            viewer_bytes_per_sec: 256 * 1024,
            viewer_frames_per_sec: 500,
            agent_bytes_per_sec: 8 * 1024 * 1024,
            viewer_backlog: 1024,
            transfer_bytes_per_sec: 64 * 1024 * 1024,
        }
    }
}

impl RelayConfig {
    /// Vérifie la cohérence des réglages.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let url = self.agent_leg_url.as_str();
        if !(url.starts_with('/') || url.starts_with("wss://")) {
            return Err(ConfigError {
                name: "agent_leg_url",
                reason: "chemin absolu (/relay) ou URL wss://",
            });
        }
        let durations = [
            ("token_ttl", self.token_ttl),
            ("hello_timeout", self.hello_timeout),
            ("agent_attach_timeout", self.agent_attach_timeout),
            ("viewer_grace", self.viewer_grace),
        ];
        for (name, value) in durations {
            if value.is_zero() || value > Duration::from_secs(3600) {
                return Err(ConfigError {
                    name,
                    reason: "de 1 ms à 1 h",
                });
            }
        }
        let counts = [
            ("max_sessions", self.max_sessions),
            ("max_sessions_per_org", self.max_sessions_per_org),
            ("max_viewers", self.max_viewers),
            ("viewer_backlog", self.viewer_backlog),
        ];
        for (name, value) in counts {
            if !(1..=65_536).contains(&value) {
                return Err(ConfigError {
                    name,
                    reason: "de 1 à 65536",
                });
            }
        }
        if self.max_sessions_per_org > self.max_sessions {
            return Err(ConfigError {
                name: "max_sessions_per_org",
                reason: "au plus max_sessions",
            });
        }
        let rates = [
            ("viewer_bytes_per_sec", self.viewer_bytes_per_sec),
            ("viewer_frames_per_sec", self.viewer_frames_per_sec),
            ("agent_bytes_per_sec", self.agent_bytes_per_sec),
            ("transfer_bytes_per_sec", self.transfer_bytes_per_sec),
        ];
        for (name, value) in rates {
            if value == 0 {
                return Err(ConfigError {
                    name,
                    reason: "strictement positif",
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_valeurs_par_defaut_sont_valides() {
        assert_eq!(RelayConfig::default().validate(), Ok(()));
    }

    #[test]
    fn les_reglages_incoherents_sont_refuses() {
        let base = RelayConfig::default();
        let cases = [
            RelayConfig {
                agent_leg_url: "http://agents/relay".into(),
                ..base.clone()
            },
            RelayConfig {
                token_ttl: Duration::ZERO,
                ..base.clone()
            },
            RelayConfig {
                max_viewers: 0,
                ..base.clone()
            },
            RelayConfig {
                viewer_frames_per_sec: 0,
                ..base.clone()
            },
            RelayConfig {
                max_sessions_per_org: 0,
                ..base.clone()
            },
            RelayConfig {
                max_sessions: 16,
                max_sessions_per_org: 17,
                ..base.clone()
            },
        ];
        for case in cases {
            assert!(case.validate().is_err(), "{case:?}");
        }
        let absolute = RelayConfig {
            agent_leg_url: "wss://agents.exemple.fr/relay".into(),
            ..base
        };
        assert_eq!(absolute.validate(), Ok(()));
    }
}
