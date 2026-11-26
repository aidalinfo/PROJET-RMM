//! Types et protocole partagés entre l'agent et le serveur.
//!
//! Amorce : seul le numéro de version du protocole est posé ici. Les messages, la poignée de main
//! et la numérotation des canaux du relais arrivent dans la tâche dédiée (CDC §4.3, mécanismes 1 à 3).

/// Version du protocole agent ⇄ serveur. Versionnée dès le jalon 0 (CDC §4.3, mécanisme 3).
pub const PROTOCOL_VERSION: u16 = 1;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_version_du_protocole_commence_a_un() {
        assert_eq!(PROTOCOL_VERSION, 1);
    }
}
