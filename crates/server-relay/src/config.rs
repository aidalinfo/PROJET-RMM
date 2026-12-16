//! Réglages du relais.

use std::time::Duration;

/// Chemin de la jambe agent sur l'écouteur agents (à côté de `/agent`).
pub const AGENT_LEG_PATH: &str = "/relay";

/// Sous-protocole WebSocket de la jambe spectateur (navigateur).
pub const VIEWER_SUBPROTOCOL: &str = "rmm.relay.v1";

/// Durée maximale d'une session par défaut (#99), provisoire.
pub const DEFAULT_MAX_SESSION_DURATION: Duration = Duration::from_secs(8 * 3600);
/// Délai d'inactivité d'une session par défaut (#99), provisoire.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(3600);
/// Borne haute de la durée maximale d'une session.
pub const MAX_SESSION_DURATION_LIMIT: Duration = Duration::from_secs(7 * 24 * 3600);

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
    /// Durée de vie maximale d'une session (terminal, bureau, fichiers), quoi qu'il s'y passe
    /// (#99). Défaut provisoire : 8 h, à valider par le commanditaire.
    pub max_session_duration: Duration,
    /// Une session terminal ou bureau sans aucune saisie d'un spectateur depuis ce délai est fermée
    /// (#99). Saisie : frappe au terminal ; clavier, souris, texte ou presse-papiers au bureau. Les
    /// transferts de fichiers n'y sont pas soumis. Défaut provisoire : 1 h, à valider par le
    /// commanditaire.
    pub idle_timeout: Duration,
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
    /// Octets du flux de l'agent gardés pour un spectateur lent (#112), au moins une trame de taille
    /// maximale ([`rmm_protocol::MAX_RELAY_FRAME_BYTES`]). Au-delà, la jambe agent vide la file de ce
    /// spectateur : le bureau reprend à la prochaine image clé, le terminal est coupé. Une session
    /// retient ainsi au plus ce plafond de trames en attente, plus la trame en cours d'écriture de
    /// chaque spectateur. Réglage interne, sans variable d'environnement.
    pub viewer_backlog_bytes: usize,
    /// Délai maximal d'écriture d'une trame vers une jambe (spectateur ou agent) qui ne lit plus
    /// (#112) : au-delà, la jambe est coupée et ce qu'elle retenait est rendu. Comme `SEND_TIMEOUT`
    /// de la passerelle. Réglage interne, sans variable d'environnement.
    pub write_timeout: Duration,
    /// Débit entrant d'un **transfert de fichiers** (jambe spectateur pour un envoi vers le poste,
    /// jambe agent pour une récupération), en octets par seconde : bien plus haut que celui d'un
    /// terminal, mais borné (ADR 0008).
    pub transfer_bytes_per_sec: u32,
    /// Enregistrement du contenu des sessions terminal (ADR 0024).
    pub recording: RecordingLimits,
}

/// Bornes de l'enregistrement des sessions terminal (ADR 0024). L'enregistrement ne ralentit
/// jamais une session : au-delà de ces bornes, du contenu est perdu et l'enregistrement est marqué
/// tronqué.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingLimits {
    /// Un lot part au plus tard après ce délai…
    pub flush_interval: Duration,
    /// … ou dès qu'il atteint cette taille encodée, en octets.
    pub flush_bytes: usize,
    /// Plafond de sortie enregistrée par session, en octets bruts ; au-delà, la sortie n'est plus
    /// enregistrée (les entrées, si).
    pub max_output_bytes: u64,
    /// Plafond des saisies enregistrées par session (trames des spectateurs), en octets encodés
    /// estimés (base64 et enveloppe de la ligne, voir `recording::input_cost`). La saisie qui le
    /// dépasserait n'est pas transmise et **la session est fermée** : la saisie est la trace
    /// principale, personne ne tape sans elle (#51).
    pub max_input_bytes: u64,
    /// Trames en attente d'écriture, au plus.
    pub queue_frames: usize,
    /// Octets en attente d'écriture, au plus (au moins une trame de taille maximale).
    pub queue_bytes: usize,
    /// Délai accordé au dernier lot et à la clôture de l'enregistrement en fin de session.
    pub close_timeout: Duration,
}

impl Default for RecordingLimits {
    fn default() -> Self {
        Self {
            flush_interval: Duration::from_secs(2),
            flush_bytes: 64 * 1024,
            max_output_bytes: 20 * 1024 * 1024,
            max_input_bytes: 4 * 1024 * 1024,
            queue_frames: 4096,
            queue_bytes: 16 * 1024 * 1024,
            close_timeout: Duration::from_secs(10),
        }
    }
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            agent_leg_url: AGENT_LEG_PATH.to_owned(),
            token_ttl: Duration::from_secs(60),
            hello_timeout: Duration::from_secs(10),
            agent_attach_timeout: Duration::from_secs(30),
            viewer_grace: Duration::from_secs(60),
            max_session_duration: DEFAULT_MAX_SESSION_DURATION,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            max_sessions: 256,
            max_sessions_per_org: 32,
            max_viewers: 8,
            viewer_bytes_per_sec: 256 * 1024,
            viewer_frames_per_sec: 500,
            agent_bytes_per_sec: 8 * 1024 * 1024,
            viewer_backlog: 1024,
            viewer_backlog_bytes: rmm_protocol::MAX_RELAY_FRAME_BYTES,
            write_timeout: Duration::from_secs(30),
            transfer_bytes_per_sec: 64 * 1024 * 1024,
            recording: RecordingLimits::default(),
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
            ("write_timeout", self.write_timeout),
        ];
        for (name, value) in durations {
            if value.is_zero() || value > Duration::from_secs(3600) {
                return Err(ConfigError {
                    name,
                    reason: "de 1 ms à 1 h",
                });
            }
        }
        if self.max_session_duration.is_zero()
            || self.max_session_duration > MAX_SESSION_DURATION_LIMIT
        {
            return Err(ConfigError {
                name: "max_session_duration",
                reason: "de 1 ms à 7 jours",
            });
        }
        if self.idle_timeout.is_zero() || self.idle_timeout > self.max_session_duration {
            return Err(ConfigError {
                name: "idle_timeout",
                reason: "de 1 ms à max_session_duration",
            });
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
        if self.viewer_backlog_bytes < rmm_protocol::MAX_RELAY_FRAME_BYTES
            || self.viewer_backlog_bytes > 1024 * 1024 * 1024
        {
            return Err(ConfigError {
                name: "viewer_backlog_bytes",
                reason: "d'une trame de taille maximale à 1 Gio",
            });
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
        self.recording.validate()
    }
}

impl RecordingLimits {
    fn validate(&self) -> Result<(), ConfigError> {
        for (name, value) in [
            ("recording.flush_interval", self.flush_interval),
            ("recording.close_timeout", self.close_timeout),
        ] {
            if value.is_zero() || value > Duration::from_secs(600) {
                return Err(ConfigError {
                    name,
                    reason: "de 1 ms à 10 min",
                });
            }
        }
        if self.flush_bytes == 0
            || self.queue_frames == 0
            || self.max_output_bytes == 0
            || self.max_input_bytes == 0
        {
            return Err(ConfigError {
                name: "recording",
                reason: "bornes strictement positives",
            });
        }
        if self.queue_bytes < rmm_protocol::MAX_RELAY_FRAME_BYTES {
            return Err(ConfigError {
                name: "recording.queue_bytes",
                reason: "au moins une trame de taille maximale",
            });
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
                max_session_duration: Duration::ZERO,
                ..base.clone()
            },
            RelayConfig {
                max_session_duration: MAX_SESSION_DURATION_LIMIT + Duration::from_secs(1),
                ..base.clone()
            },
            RelayConfig {
                idle_timeout: Duration::ZERO,
                ..base.clone()
            },
            RelayConfig {
                max_session_duration: Duration::from_secs(60),
                idle_timeout: Duration::from_secs(61),
                ..base.clone()
            },
            RelayConfig {
                viewer_backlog_bytes: rmm_protocol::MAX_RELAY_FRAME_BYTES - 1,
                ..base.clone()
            },
            RelayConfig {
                write_timeout: Duration::ZERO,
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
            RelayConfig {
                recording: RecordingLimits {
                    flush_interval: Duration::ZERO,
                    ..RecordingLimits::default()
                },
                ..base.clone()
            },
            RelayConfig {
                recording: RecordingLimits {
                    max_input_bytes: 0,
                    ..RecordingLimits::default()
                },
                ..base.clone()
            },
            RelayConfig {
                recording: RecordingLimits {
                    queue_bytes: 1024,
                    ..RecordingLimits::default()
                },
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
