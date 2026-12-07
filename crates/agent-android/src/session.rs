//! Machine à états d'une prise en main sur le téléphone (ADR 0020), sans rien d'Android : testée
//! sous Linux.
//!
//! ```text
//! Idle ──request──▶ Asking ──accepter / voir seulement──▶ Starting ──capture démarrée──▶ Live
//!   ▲                 │ refus, délai                          │ dialogue de capture refusé  │
//!   └─────────────────┴───────────────────────────────────────┴─────────────────────── end ┘
//! ```
//!
//! - **Une seule session à la fois** : une deuxième demande est refusée tant que la première vit.
//! - Chaque demande porte un **numéro** : une réponse de l'écran 3c arrivée en retard (demande
//!   expirée, puis nouvelle demande) est ignorée au lieu d'ouvrir la mauvaise session.
//! - **Le consentement est toujours demandé** (le mode `ask`/`notify`/`none` du groupe ne
//!   s'applique pas à un téléphone, ADR 0020) ; l'utilisateur peut n'accorder que la vue seule.
//! - Les entrées du technicien ne passent qu'en session ouverte, **avec la main** (pas en vue seule)
//!   et **hors pause**.
//! - **Le verrouillage du téléphone met fin à la session** (ADR 0020, décision du 07/12/2026) :
//!   dès le signal, plus aucune entrée n'est admise, et la session se ferme.

/// Réponse de l'utilisateur à l'écran de demande (3c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Refuse,
    /// Autoriser (avec la main, sauf si le technicien n'a demandé que la vue).
    Allow,
    /// Voir seulement : le technicien voit l'écran sans pouvoir agir.
    ViewOnly,
}

impl Answer {
    /// Code transmis par le pont Java (0 refus, 1 autoriser, 2 vue seule).
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Refuse),
            1 => Some(Self::Allow),
            2 => Some(Self::ViewOnly),
            _ => None,
        }
    }
}

/// Étape de la session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// Écran de demande affiché, réponse attendue.
    Asking {
        request: u64,
        view_only: bool,
    },
    /// Accepté : dialogue système de capture (`MediaProjection`) en cours.
    Starting {
        request: u64,
        view_only: bool,
    },
    /// Capture en cours.
    Live {
        request: u64,
        view_only: bool,
        paused: bool,
        /// Le téléphone a été verrouillé : la session se ferme, plus rien n'est admis.
        locked: bool,
    },
}

/// Effet d'une réponse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Réponse périmée ou hors propos : rien ne change.
    Ignored,
    Refused,
    Accepted {
        view_only: bool,
    },
}

/// Une session est déjà en cours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("une prise en main est déjà en cours sur ce téléphone")]
pub struct Busy;

#[derive(Debug, Clone)]
pub struct SessionMachine {
    phase: Phase,
    next_request: u64,
}

impl Default for SessionMachine {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            next_request: 1,
        }
    }
}

impl SessionMachine {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Nouvelle demande du technicien ; rend son numéro.
    pub fn request(&mut self, view_only: bool) -> Result<u64, Busy> {
        if self.phase != Phase::Idle {
            return Err(Busy);
        }
        let request = self.next_request;
        self.next_request = self.next_request.wrapping_add(1).max(1);
        self.phase = Phase::Asking { request, view_only };
        Ok(request)
    }

    /// Réponse de l'utilisateur à la demande `request`.
    pub fn answer(&mut self, request: u64, answer: Answer) -> Outcome {
        let Phase::Asking {
            request: current,
            view_only,
        } = self.phase
        else {
            return Outcome::Ignored;
        };
        if current != request {
            return Outcome::Ignored;
        }
        match answer {
            Answer::Refuse => {
                self.phase = Phase::Idle;
                Outcome::Refused
            }
            Answer::Allow | Answer::ViewOnly => {
                // Le technicien qui n'a demandé que la vue ne reçoit jamais la main.
                let view_only = view_only || answer == Answer::ViewOnly;
                self.phase = Phase::Starting { request, view_only };
                Outcome::Accepted { view_only }
            }
        }
    }

    /// La capture a démarré pour la demande en cours ; rend `false` si rien n'attendait de capture.
    pub fn capture_started(&mut self) -> bool {
        let Phase::Starting { request, view_only } = self.phase else {
            return false;
        };
        self.phase = Phase::Live {
            request,
            view_only,
            paused: false,
            locked: false,
        };
        true
    }

    /// Le téléphone a été verrouillé (ou son écran éteint) pendant la session : plus aucune entrée
    /// n'est admise jusqu'à la fin. Rend le numéro de la session ouverte, s'il y en a une, la première
    /// fois seulement. Avant la capture (déverrouillage demandé par l'écran 3c), rien ne change.
    pub fn lock_screen(&mut self) -> Option<u64> {
        match &mut self.phase {
            Phase::Live {
                request, locked, ..
            } if !*locked => {
                *locked = true;
                Some(*request)
            }
            _ => None,
        }
    }

    /// Pause (ou reprise) du contrôle par l'utilisateur. Rend le nouvel état s'il a changé ; sans
    /// effet en vue seule (rien à mettre en pause) et hors session.
    pub fn set_paused(&mut self, paused: bool) -> Option<bool> {
        match &mut self.phase {
            Phase::Live {
                view_only: false,
                paused: current,
                locked: false,
                ..
            } if *current != paused => {
                *current = paused;
                Some(paused)
            }
            _ => None,
        }
    }

    /// Vrai si une entrée du technicien peut être appliquée.
    pub fn input_allowed(&self) -> bool {
        matches!(
            self.phase,
            Phase::Live {
                view_only: false,
                paused: false,
                locked: false,
                ..
            }
        )
    }

    /// Vrai si le téléphone a été verrouillé pendant la session en cours.
    pub fn locked(&self) -> bool {
        matches!(self.phase, Phase::Live { locked: true, .. })
    }

    /// Vrai si la session en cours est en vue seule.
    pub fn view_only(&self) -> bool {
        matches!(
            self.phase,
            Phase::Asking {
                view_only: true,
                ..
            } | Phase::Starting {
                view_only: true,
                ..
            } | Phase::Live {
                view_only: true,
                ..
            }
        )
    }

    /// Numéro de la demande en cours, s'il y en a une.
    pub fn current(&self) -> Option<u64> {
        match self.phase {
            Phase::Idle => None,
            Phase::Asking { request, .. }
            | Phase::Starting { request, .. }
            | Phase::Live { request, .. } => Some(request),
        }
    }

    /// Fin de la session `request` (refus, délai, fin de capture, fin par l'une des parties).
    /// Une fin qui vise une demande déjà remplacée est ignorée.
    pub fn end(&mut self, request: u64) {
        if self.current() == Some(request) {
            self.phase = Phase::Idle;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parcours_complet_avec_la_main() {
        let mut machine = SessionMachine::default();
        let request = machine.request(false).expect("demande");
        assert!(!machine.input_allowed(), "rien avant l'accord");
        assert_eq!(
            machine.answer(request, Answer::Allow),
            Outcome::Accepted { view_only: false }
        );
        assert!(!machine.input_allowed(), "rien avant la capture");
        assert!(machine.capture_started());
        assert!(machine.input_allowed());
        machine.end(request);
        assert_eq!(machine.phase(), Phase::Idle);
        assert!(!machine.input_allowed());
    }

    #[test]
    fn une_seule_session_a_la_fois() {
        let mut machine = SessionMachine::default();
        let first = machine.request(false).expect("demande");
        assert_eq!(machine.request(true), Err(Busy));
        machine.end(first);
        let second = machine.request(true).expect("nouvelle demande");
        assert_ne!(first, second);
    }

    #[test]
    fn une_reponse_perimee_est_ignoree() {
        let mut machine = SessionMachine::default();
        let old = machine.request(false).expect("demande");
        machine.end(old); // délai dépassé
        let new = machine.request(false).expect("demande");
        assert_eq!(machine.answer(old, Answer::Allow), Outcome::Ignored);
        assert_eq!(
            machine.phase(),
            Phase::Asking {
                request: new,
                view_only: false
            }
        );
        // Une fin visant l'ancienne demande ne ferme pas la nouvelle.
        machine.end(old);
        assert_eq!(machine.current(), Some(new));
        // Une seconde réponse à la même demande est ignorée.
        assert_eq!(machine.answer(new, Answer::Refuse), Outcome::Refused);
        assert_eq!(machine.answer(new, Answer::Allow), Outcome::Ignored);
    }

    #[test]
    fn la_vue_seule_bloque_toute_entree() {
        // Accordée par l'utilisateur alors que le technicien demandait la main.
        let mut machine = SessionMachine::default();
        let request = machine.request(false).expect("demande");
        assert_eq!(
            machine.answer(request, Answer::ViewOnly),
            Outcome::Accepted { view_only: true }
        );
        assert!(machine.capture_started());
        assert!(machine.view_only());
        assert!(!machine.input_allowed());
        assert_eq!(machine.set_paused(true), None, "rien à mettre en pause");

        // Demandée par le technicien : « Autoriser » ne lui donne pas la main.
        let mut machine = SessionMachine::default();
        let request = machine.request(true).expect("demande");
        assert_eq!(
            machine.answer(request, Answer::Allow),
            Outcome::Accepted { view_only: true }
        );
        assert!(machine.capture_started());
        assert!(!machine.input_allowed());
    }

    #[test]
    fn la_pause_suspend_les_entrees() {
        let mut machine = SessionMachine::default();
        let request = machine.request(false).expect("demande");
        machine.answer(request, Answer::Allow);
        assert_eq!(
            machine.set_paused(true),
            None,
            "pas de pause avant la capture"
        );
        machine.capture_started();
        assert_eq!(machine.set_paused(true), Some(true));
        assert!(!machine.input_allowed());
        assert_eq!(machine.set_paused(true), None, "déjà en pause");
        assert_eq!(machine.set_paused(false), Some(false));
        assert!(machine.input_allowed());
    }

    #[test]
    fn le_verrouillage_bloque_toute_entree_jusqu_a_la_fin() {
        let mut machine = SessionMachine::default();
        let request = machine.request(false).expect("demande");
        machine.answer(request, Answer::Allow);
        // Verrouillé avant la capture (l'écran 3c fait déverrouiller) : rien ne change.
        assert_eq!(machine.lock_screen(), None);
        assert!(machine.capture_started());
        assert!(machine.input_allowed());
        assert_eq!(machine.lock_screen(), Some(request));
        assert!(
            !machine.input_allowed(),
            "aucun geste sur l'écran verrouillé"
        );
        assert_eq!(machine.lock_screen(), None, "signalé une seule fois");
        assert_eq!(
            machine.set_paused(true),
            None,
            "la reprise ne rend pas la main"
        );
        assert_eq!(machine.set_paused(false), None);
        assert!(!machine.input_allowed());
        machine.end(request);
        assert_eq!(machine.phase(), Phase::Idle);
        assert_eq!(machine.lock_screen(), None, "hors session");
    }

    #[test]
    fn un_refus_ou_une_capture_absente_ne_demarre_rien() {
        let mut machine = SessionMachine::default();
        let request = machine.request(false).expect("demande");
        assert!(!machine.capture_started(), "pas de capture sans accord");
        assert_eq!(machine.answer(request, Answer::Refuse), Outcome::Refused);
        assert_eq!(machine.phase(), Phase::Idle);
        assert!(!machine.capture_started());
    }

    #[test]
    fn les_codes_du_pont_java() {
        assert_eq!(Answer::from_code(0), Some(Answer::Refuse));
        assert_eq!(Answer::from_code(1), Some(Answer::Allow));
        assert_eq!(Answer::from_code(2), Some(Answer::ViewOnly));
        assert_eq!(Answer::from_code(3), None);
    }
}
