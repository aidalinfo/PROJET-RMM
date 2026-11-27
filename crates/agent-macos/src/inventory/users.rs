//! Utilisateurs connectés : l'utilisateur de la console d'abord ([`crate::session`]), puis les
//! sessions de terminal et SSH de `who`.
//!
//! ```text
//! alice            console      Nov 23 18:41
//! alice            ttys002      Nov 26 21:19
//! admin            ttys001      Nov 26 21:10 (192.168.1.20)
//! ```

/// Noms des comptes listés par `who`, sans doublon, dans l'ordre d'apparition.
pub fn parse_who(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for name in text
        .lines()
        .filter_map(|line| line.split_whitespace().next())
    {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// Ajoute à `users` les noms de `more` qui n'y sont pas encore.
pub fn merge(users: &mut Vec<String>, more: Vec<String>) {
    for name in more {
        if !users.contains(&name) {
            users.push(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    #[test]
    fn les_comptes_de_who_sont_lus_sans_doublon() {
        let text = std::fs::read_to_string(format!("{FIXTURES}/who.txt")).expect("fixture");
        assert_eq!(parse_who(&text), ["alice", "admin"]);
        assert!(parse_who("").is_empty());
    }

    #[test]
    fn l_utilisateur_de_la_console_reste_en_tete() {
        let mut users = vec!["bob".to_owned()];
        merge(&mut users, vec!["alice".into(), "bob".into()]);
        assert_eq!(users, ["bob", "alice"]);
    }
}
