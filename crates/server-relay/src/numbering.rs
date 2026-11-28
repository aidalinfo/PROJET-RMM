//! Bureau distant : numérotation des entrées et des `ping` rattachée à la jambe spectateur.
//!
//! Le navigateur numérote ses entrées (`input_seq`) et ses `ping` (`seq`) ; l'agent écrit dans
//! l'en-tête de chaque image le numéro de la **dernière entrée appliquée**, et répond `pong` avec
//! le numéro du `ping`. L'agent n'a qu'un flux par session : avec plusieurs spectateurs, il ne sait
//! pas à qui appartient une entrée, et un écho diffusé tel quel peut porter le numéro d'un autre
//! spectateur (latence attribuée à la mauvaise entrée, défaut D2 de la recette du lot 4).
//!
//! Le relais, qui voit chaque jambe, rattache donc les numéros à leur spectateur :
//!
//! 1. chaque entrée et chaque `ping` d'un spectateur reçoit un **numéro de session**
//!    ([`SessionSeq`], croissant, partagé par toutes les jambes), attribué **sous le même verrou**
//!    que sa mise en file vers l'agent : l'agent reçoit les entrées dans l'ordre de leurs numéros ;
//! 2. la jambe garde la correspondance (numéro de session → numéro du spectateur) de ce qu'elle a
//!    envoyé ([`ViewerSeq`]) ;
//! 3. pour chaque image diffusée, le relais réécrit l'en-tête pour ce spectateur : le numéro
//!    de session `G` qu'a écrit l'agent dit que toutes les entrées numérotées jusqu'à `G` sont
//!    appliquées ; le spectateur reçoit le numéro de **sa** dernière entrée parmi elles. Un
//!    spectateur mesure donc sa latence même quand un autre spectateur agit aussi ;
//! 4. un `pong` ne revient qu'au spectateur qui a envoyé le `ping`, avec son numéro à lui.
//!
//! **Compatibilité** : rien ne change pour l'agent (il recopie des numéros, comme avant) ni pour le
//! navigateur (il ne voit que ses propres numéros, comme avant). Un agent déjà déployé fonctionne
//! tel quel ; aucun champ n'est ajouté au protocole.
//!
//! Coût : une image est copiée pour chaque spectateur (l'en-tête réécrit diffère d'une jambe à
//! l'autre) ; l'agent n'encode toujours qu'une fois.

use std::collections::VecDeque;

use rmm_protocol::desktop::Numbered;

/// Entrées en attente d'écho gardées par jambe ; au-delà, les plus anciennes sont oubliées (le
/// navigateur borne aussi les siennes, à 512).
const MAX_PENDING_INPUTS: usize = 1024;
/// `ping` en attente de `pong` gardés par jambe (un toutes les deux secondes côté console).
const MAX_PENDING_PINGS: usize = 16;

/// `a` est-il au plus `b`, sur des numéros de 32 bits qui reviennent à zéro ?
fn not_after(a: u32, b: u32) -> bool {
    b.wrapping_sub(a) < 1 << 31
}

/// Compteur des numéros de session (à garder sous un verrou avec la mise en file vers l'agent).
#[derive(Debug)]
pub(crate) struct SessionSeq {
    next: u32,
}

impl Default for SessionSeq {
    fn default() -> Self {
        Self { next: 1 }
    }
}

impl SessionSeq {
    /// Numéro suivant. Jamais zéro : c'est ce qu'écrit un agent qui n'a encore rien appliqué.
    pub(crate) fn take(&mut self) -> u32 {
        let seq = self.next;
        self.next = match seq.wrapping_add(1) {
            0 => 1,
            next => next,
        };
        seq
    }
}

/// Correspondance des numéros d'une jambe spectateur.
#[derive(Debug, Default)]
pub(crate) struct ViewerSeq {
    /// Entrées envoyées à l'agent, dans l'ordre : (numéro de session, numéro du spectateur).
    inputs: VecDeque<(u32, u32)>,
    pings: VecDeque<(u32, u32)>,
    /// Numéro (du spectateur) écrit dans l'en-tête de ses images : sa dernière entrée appliquée.
    acked: u32,
    started: bool,
}

impl ViewerSeq {
    /// Message numéroté parti vers l'agent sous le numéro de session `session`.
    pub(crate) fn sent(&mut self, kind: Numbered, session: u32, viewer: u32) {
        let (queue, max) = match kind {
            Numbered::Input => {
                if !self.started {
                    // Avant le premier écho, l'en-tête porte un numéro que ce spectateur n'a pas
                    // envoyé : celui qui précède sa première entrée.
                    self.started = true;
                    self.acked = viewer.wrapping_sub(1);
                }
                (&mut self.inputs, MAX_PENDING_INPUTS)
            }
            Numbered::Ping => (&mut self.pings, MAX_PENDING_PINGS),
        };
        if queue.len() == max {
            queue.pop_front();
        }
        queue.push_back((session, viewer));
    }

    /// Image dont l'en-tête (écrit par l'agent) dit appliquées les entrées jusqu'au numéro de
    /// session `applied` : rend le numéro à écrire pour ce spectateur.
    pub(crate) fn shown(&mut self, applied: u32) -> u32 {
        while let Some(&(session, viewer)) = self.inputs.front() {
            if !not_after(session, applied) {
                break;
            }
            self.acked = viewer;
            self.inputs.pop_front();
        }
        self.acked
    }

    /// `pong` de l'agent au numéro de session `session` : le numéro du spectateur s'il s'agit d'un
    /// de ses `ping`, sinon `None` (le `pong` d'un autre spectateur ne lui est pas remis).
    pub(crate) fn pong(&mut self, session: u32) -> Option<u32> {
        let at = self.pings.iter().position(|&(s, _)| s == session)?;
        // Les `ping` plus anciens resteront sans réponse : oubliés avec lui.
        self.pings
            .drain(..=at)
            .next_back()
            .map(|(_, viewer)| viewer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_compteur_de_session_croit_et_saute_zero() {
        let mut seq = SessionSeq::default();
        assert_eq!(seq.take(), 1);
        assert_eq!(seq.take(), 2);
        seq.next = u32::MAX;
        assert_eq!(seq.take(), u32::MAX);
        assert_eq!(seq.take(), 1);
    }

    #[test]
    fn chaque_spectateur_recoit_sa_derniere_entree_appliquee() {
        // Deux spectateurs aux mêmes numéros locaux, entrées entrelacées.
        let mut session = SessionSeq::default();
        let (mut a, mut b) = (ViewerSeq::default(), ViewerSeq::default());
        for local in 1..=3 {
            a.sent(Numbered::Input, session.take(), local); // 1, 3, 5
            b.sent(Numbered::Input, session.take(), local); // 2, 4, 6
        }
        // L'agent a appliqué jusqu'à la 4ᵉ entrée de la session (2ᵉ de b, après la 2ᵉ de a).
        assert_eq!(a.shown(4), 2);
        assert_eq!(b.shown(4), 2);
        // Puis la 5ᵉ (3ᵉ de a) : b n'a rien de nouveau, a avance.
        assert_eq!(a.shown(5), 3);
        assert_eq!(b.shown(5), 2);
        assert_eq!(b.shown(6), 3);
        // Les images suivantes répètent le dernier écho.
        assert_eq!(a.shown(6), 3);
    }

    #[test]
    fn avant_le_premier_echo_l_en_tete_ne_porte_pas_un_numero_envoye() {
        let mut viewer = ViewerSeq::default();
        // Aucune entrée : la console n'attend rien, zéro convient.
        assert_eq!(viewer.shown(7), 0);
        viewer.sent(Numbered::Input, 10, 500);
        viewer.sent(Numbered::Input, 11, 501);
        // L'agent n'a appliqué que des entrées antérieures (d'un autre spectateur).
        assert_eq!(viewer.shown(9), 499);
        assert_eq!(viewer.shown(10), 500);
    }

    #[test]
    fn les_numeros_qui_reviennent_a_zero_restent_ordonnes() {
        assert!(not_after(u32::MAX, 1));
        assert!(!not_after(1, u32::MAX));
        assert!(not_after(5, 5));
        let mut viewer = ViewerSeq::default();
        viewer.sent(Numbered::Input, u32::MAX, 0);
        viewer.sent(Numbered::Input, 1, 1);
        assert_eq!(viewer.shown(u32::MAX), 0);
        assert_eq!(viewer.shown(1), 1);
        // Un agent qui n'a rien appliqué écrit zéro : rien n'est confirmé.
        let mut fresh = ViewerSeq::default();
        fresh.sent(Numbered::Input, 1, 42);
        assert_eq!(fresh.shown(0), 41);
    }

    #[test]
    fn un_pong_ne_revient_qu_au_spectateur_du_ping() {
        let mut session = SessionSeq::default();
        let (mut a, mut b) = (ViewerSeq::default(), ViewerSeq::default());
        let ping_a = session.take();
        a.sent(Numbered::Ping, ping_a, 7);
        let ping_b = session.take();
        b.sent(Numbered::Ping, ping_b, 7);
        assert_eq!(a.pong(ping_b), None);
        assert_eq!(b.pong(ping_a), None);
        assert_eq!(a.pong(ping_a), Some(7));
        assert_eq!(b.pong(ping_b), Some(7));
        // Déjà répondu.
        assert_eq!(a.pong(ping_a), None);
    }

    #[test]
    fn les_attentes_sont_bornees() {
        let mut viewer = ViewerSeq::default();
        for n in 0..(MAX_PENDING_PINGS as u32 + 4) {
            viewer.sent(Numbered::Ping, n + 1, n);
        }
        assert_eq!(viewer.pings.len(), MAX_PENDING_PINGS);
        assert_eq!(viewer.pong(1), None, "le plus ancien est oublié");
        for n in 0..(MAX_PENDING_INPUTS as u32 + 4) {
            viewer.sent(Numbered::Input, n + 1, n);
        }
        assert_eq!(viewer.inputs.len(), MAX_PENDING_INPUTS);
    }
}
