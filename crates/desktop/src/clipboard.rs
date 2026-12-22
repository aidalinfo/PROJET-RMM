//! Relais du presse-papiers entre le poste et les spectateurs, et ce qu'il en dit au journal.
//!
//! Le journal doit permettre de dire **où** un copier-coller s'est perdu, sans se remplir ni jamais
//! rien révéler du contenu :
//!
//! - chaque [`Note`] n'est émise qu'**une fois par session** : les échecs en `warn!`, les étapes
//!   franchies en `info!` (sans elles, « aucun échec » ne se distingue pas de « rien n'est arrivé ») ;
//! - une [`Note`] ne transporte **ni texte, ni longueur, ni empreinte** : seulement ce qui s'est passé
//!   et l'erreur du système.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use rmm_protocol::desktop::{DesktopControl, MAX_CLIPBOARD_BYTES};

use crate::DesktopError;

/// Presse-papiers texte du poste. Vit sur le fil du presse-papiers.
pub trait Clipboard: Send + 'static {
    /// Compteur de modifications (change à chaque copie sur le poste) ; `None` : illisible.
    fn sequence(&mut self) -> Option<i64>;
    /// Texte du presse-papiers (`None` : pas de texte).
    fn read_text(&mut self) -> Result<Option<String>, DesktopError>;
    fn write_text(&mut self, text: &str) -> Result<(), DesktopError>;
    /// Règle d'accès que le système applique à ce programme, pour le journal (`None` : sans objet).
    fn access(&mut self) -> Option<&'static str> {
        None
    }
}

/// Ce que devient une copie faite sur le poste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalCopy {
    /// Partie vers les spectateurs.
    Relayed,
    /// Pas de texte (image, fichier…), ou texte vide.
    NoText,
    /// Texte que le technicien vient de déposer : pas d'écho.
    Echo,
    /// Texte au-delà de la taille admise par le protocole.
    TooLarge,
    /// File vers le service pleine : copie perdue.
    QueueFull,
}

/// Fait à porter au journal, une fois par session. Ne contient jamais le contenu du presse-papiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// Relais démarré, compteur lisible.
    Started {
        access: Option<&'static str>,
    },
    /// Compteur illisible (au démarrage ou en cours de session) : les copies du poste ne sont plus vues.
    NoSequence {
        access: Option<&'static str>,
    },
    /// Un texte du technicien est arrivé jusqu'ici (noté **avant** l'écriture, qui peut bloquer).
    Received {
        empty: bool,
    },
    Written,
    WriteFailed(DesktopError),
    /// Écriture acceptée par le système, mais compteur inchangé.
    WriteWithoutEffect,
    /// Le compteur a changé : une copie a été vue (noté **avant** la lecture, qui peut bloquer).
    CopySeen,
    Copy(LocalCopy),
    ReadFailed(DesktopError),
}

impl Note {
    /// Échec : `warn!` ; sinon étape franchie : `info!`.
    pub fn is_failure(&self) -> bool {
        match self {
            Self::NoSequence { .. }
            | Self::WriteFailed(_)
            | Self::WriteWithoutEffect
            | Self::ReadFailed(_)
            | Self::Copy(LocalCopy::TooLarge | LocalCopy::QueueFull) => true,
            Self::Started { .. }
            | Self::Received { .. }
            | Self::Written
            | Self::CopySeen
            | Self::Copy(LocalCopy::Relayed | LocalCopy::NoText | LocalCopy::Echo) => false,
        }
    }

    /// Même cause : le détail de l'erreur ne compte pas (un message variable ne doit pas noyer le
    /// journal).
    fn same_cause(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Copy(a), Self::Copy(b)) => a == b,
            // Un premier envoi vide ne doit pas masquer le premier vrai texte.
            (Self::Received { empty: a }, Self::Received { empty: b }) => a == b,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let access = |access: &Option<&'static str>| access.unwrap_or("non précisé");
        match self {
            Self::Started { access: rule } => write!(
                f,
                "relais démarré, compteur de modifications lisible (accès : {})",
                access(rule)
            ),
            Self::NoSequence { access: rule } => write!(
                f,
                "compteur de modifications indisponible, les copies du poste ne seront pas relayées \
                 (accès : {})",
                access(rule)
            ),
            Self::Received { empty: false } => f.write_str("premier texte reçu du technicien"),
            Self::Received { empty: true } => f.write_str("texte vide reçu du technicien"),
            Self::Written => f.write_str("texte du technicien écrit sur le poste"),
            Self::WriteFailed(error) => write!(f, "texte du technicien non écrit : {error}"),
            Self::WriteWithoutEffect => f.write_str(
                "écriture acceptée par le système, mais compteur de modifications inchangé",
            ),
            Self::CopySeen => f.write_str("première copie vue sur le poste"),
            Self::Copy(LocalCopy::Relayed) => f.write_str("copie du poste relayée"),
            Self::Copy(LocalCopy::NoText) => f.write_str("copie du poste sans texte, ignorée"),
            Self::Copy(LocalCopy::Echo) => {
                f.write_str("copie du poste identique au texte du technicien, non renvoyée")
            }
            Self::Copy(LocalCopy::TooLarge) => {
                f.write_str("copie du poste trop longue, non relayée")
            }
            Self::Copy(LocalCopy::QueueFull) => {
                f.write_str("copie du poste non relayée (file pleine)")
            }
            Self::ReadFailed(error) => write!(f, "copie du poste illisible : {error}"),
        }
    }
}

/// Porte `note` au journal de l'assistant.
pub fn log(note: &Note) {
    if note.is_failure() {
        tracing::warn!("presse-papiers : {note}");
    } else {
        tracing::info!("presse-papiers : {note}");
    }
}

/// Relais dans les deux sens. `send` envoie un contrôle au service (`false` : file pleine), `journal`
/// reçoit chaque [`Note`] une seule fois.
pub struct ClipboardRelay<S, J> {
    clipboard: Box<dyn Clipboard>,
    send: S,
    journal: J,
    noted: Vec<Note>,
    seen: Option<i64>,
    last_set: Option<String>,
}

impl<S: FnMut(&DesktopControl) -> bool, J: FnMut(&Note)> ClipboardRelay<S, J> {
    /// Relève l'état de départ : ce qui est déjà dans le presse-papiers n'est pas envoyé.
    pub fn new(mut clipboard: Box<dyn Clipboard>, send: S, journal: J) -> Self {
        let seen = clipboard.sequence();
        let access = clipboard.access();
        let mut relay = Self {
            clipboard,
            send,
            journal,
            noted: Vec::new(),
            seen,
            last_set: None,
        };
        relay.note(if seen.is_some() {
            Note::Started { access }
        } else {
            Note::NoSequence { access }
        });
        relay
    }

    /// Relaie jusqu'à `stop` ou la fermeture de `incoming`, en relevant le poste toutes les `poll`.
    pub fn run(&mut self, incoming: &Receiver<String>, stop: &AtomicBool, poll: Duration) {
        while !stop.load(Ordering::SeqCst) {
            match incoming.recv_timeout(poll) {
                Ok(text) => self.receive(text),
                Err(RecvTimeoutError::Timeout) => self.poll(),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn note(&mut self, note: Note) {
        if self.noted.iter().any(|known| known.same_cause(&note)) {
            return;
        }
        (self.journal)(&note);
        self.noted.push(note);
    }

    /// Dépose sur le poste un texte du technicien.
    fn receive(&mut self, text: String) {
        self.note(Note::Received {
            empty: text.is_empty(),
        });
        let before = self.clipboard.sequence();
        let written = self.clipboard.write_text(&text);
        self.seen = self.clipboard.sequence();
        match written {
            Ok(()) => {
                self.last_set = Some(text);
                if before.is_some() && self.seen == before {
                    self.note(Note::WriteWithoutEffect);
                } else {
                    self.note(Note::Written);
                }
            }
            Err(error) => self.note(Note::WriteFailed(error)),
        }
        // Perdu pendant l'écriture : la relève suivante n'y verrait aucun changement.
        self.note_lost_sequence();
    }

    /// Signale un compteur devenu illisible.
    fn note_lost_sequence(&mut self) {
        if self.seen.is_none() {
            let access = self.clipboard.access();
            self.note(Note::NoSequence { access });
        }
    }

    /// Relève une éventuelle copie faite sur le poste.
    fn poll(&mut self) {
        let now = self.clipboard.sequence();
        if now == self.seen {
            return;
        }
        self.seen = now;
        if now.is_none() {
            self.note_lost_sequence();
            return;
        }
        self.note(Note::CopySeen);
        match self.clipboard.read_text() {
            Ok(text) => {
                let copy = self.relay_copy(text.unwrap_or_default());
                self.note(Note::Copy(copy));
            }
            Err(error) => self.note(Note::ReadFailed(error)),
        }
    }

    fn relay_copy(&mut self, text: String) -> LocalCopy {
        if text.is_empty() {
            LocalCopy::NoText
        } else if self.last_set.as_deref() == Some(text.as_str()) {
            LocalCopy::Echo
        } else if text.len() > MAX_CLIPBOARD_BYTES {
            LocalCopy::TooLarge
        } else if (self.send)(&DesktopControl::Clipboard { text }) {
            LocalCopy::Relayed
        } else {
            LocalCopy::QueueFull
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex, PoisonError};

    use super::*;

    /// Presse-papiers simulé, partagé avec le test qui joue l'utilisateur du poste.
    #[derive(Default)]
    struct State {
        sequence: Option<i64>,
        text: Option<String>,
        read_error: Option<String>,
        write_error: Option<String>,
        /// L'écriture rend « réussi » sans rien changer.
        inert: bool,
        /// Le compteur devient illisible à la première écriture.
        lost_on_write: bool,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<State>>);

    impl Fake {
        fn new() -> Self {
            let fake = Self::default();
            fake.with(|state| state.sequence = Some(7));
            fake
        }

        fn with<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
            change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
        }

        /// Copie faite par l'utilisateur du poste.
        fn copy(&self, text: Option<&str>) {
            self.with(|state| {
                state.text = text.map(str::to_owned);
                state.sequence = state.sequence.map(|n| n + 1);
            });
        }
    }

    impl Clipboard for Fake {
        fn sequence(&mut self) -> Option<i64> {
            self.with(|state| state.sequence)
        }

        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            self.with(|state| match &state.read_error {
                Some(error) => Err(DesktopError::other("test", error.clone())),
                None => Ok(state.text.clone()),
            })
        }

        fn write_text(&mut self, text: &str) -> Result<(), DesktopError> {
            self.with(|state| {
                if let Some(error) = &state.write_error {
                    return Err(DesktopError::other("test", error.clone()));
                }
                if !state.inert {
                    state.text = Some(text.to_owned());
                    state.sequence = state.sequence.map(|n| n + 2);
                }
                if state.lost_on_write {
                    state.sequence = None;
                }
                Ok(())
            })
        }

        fn access(&mut self) -> Option<&'static str> {
            Some("autorisé")
        }
    }

    /// Joue `play` sur un relais et rend les textes envoyés et les notes du journal.
    fn session(
        fake: &Fake,
        accepts: bool,
        play: impl FnOnce(&mut dyn FnMut(Option<&str>)),
    ) -> (Vec<String>, Vec<Note>) {
        let sent = RefCell::new(Vec::new());
        let notes = RefCell::new(Vec::new());
        let mut relay = ClipboardRelay::new(
            Box::new(fake.clone()),
            |control: &DesktopControl| {
                if let DesktopControl::Clipboard { text } = control
                    && accepts
                {
                    sent.borrow_mut().push(text.clone());
                }
                accepts
            },
            |note: &Note| notes.borrow_mut().push(note.clone()),
        );
        // `Some` : texte du technicien ; `None` : relève du poste.
        play(&mut |step| match step {
            Some(text) => relay.receive(text.to_owned()),
            None => relay.poll(),
        });
        drop(relay);
        (sent.into_inner(), notes.into_inner())
    }

    const STARTED: Note = Note::Started {
        access: Some("autorisé"),
    };

    #[test]
    fn les_deux_sens_passent_et_chaque_etape_n_est_notee_qu_une_fois() {
        let fake = Fake::new();
        fake.with(|state| state.text = Some("déjà là".into()));
        let (sent, notes) = session(&fake, true, |step| {
            step(None);
            step(Some("du technicien"));
            step(Some("encore"));
            step(None);
            fake.copy(Some("du poste"));
            step(None);
            fake.copy(Some("du poste, encore"));
            step(None);
        });
        assert_eq!(sent, ["du poste", "du poste, encore"]);
        assert_eq!(
            notes,
            [
                STARTED,
                Note::Received { empty: false },
                Note::Written,
                Note::CopySeen,
                Note::Copy(LocalCopy::Relayed),
            ]
        );
        assert!(!notes.iter().any(Note::is_failure));
    }

    #[test]
    fn un_compteur_indisponible_est_signale_des_le_demarrage_une_seule_fois() {
        let fake = Fake::default();
        let (sent, notes) = session(&fake, true, |step| {
            fake.copy(Some("jamais vu"));
            step(None);
            step(None);
        });
        assert!(sent.is_empty());
        assert_eq!(
            notes,
            [Note::NoSequence {
                access: Some("autorisé")
            }]
        );
        assert!(notes.iter().all(Note::is_failure));
    }

    #[test]
    fn un_compteur_perdu_en_cours_de_session_est_signale() {
        let fake = Fake::new();
        let (_, notes) = session(&fake, true, |step| {
            fake.with(|state| state.sequence = None);
            step(None);
        });
        assert!(
            matches!(notes.get(1), Some(Note::NoSequence { .. })),
            "{notes:?}"
        );
    }

    #[test]
    fn un_compteur_perdu_pendant_une_ecriture_est_signale_une_seule_fois() {
        let fake = Fake::new();
        fake.with(|state| state.lost_on_write = true);
        let (_, notes) = session(&fake, true, |step| {
            step(Some("a"));
            step(None);
            step(Some("b"));
            step(None);
        });
        assert_eq!(
            notes,
            [
                STARTED,
                Note::Received { empty: false },
                Note::Written,
                Note::NoSequence {
                    access: Some("autorisé")
                },
            ]
        );
    }

    #[test]
    fn un_premier_envoi_vide_ne_masque_pas_le_texte_suivant() {
        let fake = Fake::new();
        let (_, notes) = session(&fake, true, |step| {
            step(Some(""));
            step(Some("a"));
            step(Some(""));
            step(Some("b"));
        });
        assert_eq!(
            notes,
            [
                STARTED,
                Note::Received { empty: true },
                Note::Written,
                Note::Received { empty: false },
            ]
        );
    }

    #[test]
    fn les_echecs_sont_notes_une_fois_par_cause_meme_si_le_message_change() {
        let fake = Fake::new();
        let (sent, notes) = session(&fake, true, |step| {
            for attempt in 0..3 {
                fake.with(|state| {
                    state.write_error = Some(format!("écriture {attempt}"));
                    state.read_error = Some(format!("lecture {attempt}"));
                });
                step(Some("a"));
                fake.copy(Some("b"));
                step(None);
            }
        });
        assert!(sent.is_empty());
        let failures: Vec<&Note> = notes.iter().filter(|note| note.is_failure()).collect();
        assert_eq!(
            failures,
            [
                &Note::WriteFailed(DesktopError::other("test", "écriture 0")),
                &Note::ReadFailed(DesktopError::other("test", "lecture 0")),
            ]
        );
    }

    #[test]
    fn une_ecriture_acceptee_sans_effet_est_un_echec() {
        let fake = Fake::new();
        fake.with(|state| state.inert = true);
        let (_, notes) = session(&fake, true, |step| step(Some("perdu")));
        assert_eq!(notes.last(), Some(&Note::WriteWithoutEffect));
    }

    #[test]
    fn une_copie_non_relayee_dit_pourquoi() {
        let fake = Fake::new();
        let (sent, notes) = session(&fake, true, |step| {
            step(Some("écho"));
            fake.copy(Some("écho"));
            step(None);
            fake.copy(None);
            step(None);
            fake.copy(Some(""));
            step(None);
            fake.copy(Some(&"x".repeat(MAX_CLIPBOARD_BYTES + 1)));
            step(None);
        });
        assert!(sent.is_empty());
        let copies: Vec<Note> = notes
            .into_iter()
            .filter(|note| matches!(note, Note::Copy(_)))
            .collect();
        assert_eq!(
            copies,
            [LocalCopy::Echo, LocalCopy::NoText, LocalCopy::TooLarge].map(Note::Copy)
        );

        let fake = Fake::new();
        let (_, notes) = session(&fake, false, |step| {
            fake.copy(Some("file pleine"));
            step(None);
        });
        assert_eq!(notes.last(), Some(&Note::Copy(LocalCopy::QueueFull)));
    }

    #[test]
    fn le_journal_ne_revele_jamais_le_contenu() {
        const SECRET: &str = "mot-de-passe-tres-secret";
        let fake = Fake::new();
        let (sent, notes) = session(&fake, true, |step| {
            step(Some(SECRET));
            fake.copy(Some(SECRET));
            step(None);
            fake.copy(Some("autre-secret"));
            step(None);
        });
        assert_eq!(sent, ["autre-secret"]);
        assert!(notes.len() > 4);
        for note in notes {
            let line = format!("{note} {note:?}");
            assert!(!line.contains("secret"), "{line}");
            assert!(!line.contains(char::is_numeric), "pas de longueur : {line}");
        }
    }

    #[test]
    fn la_boucle_s_arrete_quand_le_service_ferme_la_file() {
        let (sender, incoming) = std::sync::mpsc::channel();
        sender.send("bonjour".to_owned()).expect("file ouverte");
        drop(sender);
        let fake = Fake::new();
        ClipboardRelay::new(Box::new(fake.clone()), |_: &DesktopControl| true, log).run(
            &incoming,
            &AtomicBool::new(false),
            Duration::from_millis(1),
        );
        assert_eq!(
            fake.with(|state| state.text.clone()),
            Some("bonjour".into())
        );
    }
}
