//! Descripteurs de sécurité au format SDDL, construits sans appel au système.
//!
//! - `D:P` : liste de contrôle d'accès **protégée** (l'héritage du parent est coupé : sous
//!   `C:\ProgramData`, il donnerait aux utilisateurs le droit de créer des fichiers) ;
//! - `SY` : `SYSTEM` ; `BA` : groupe des administrateurs ;
//! - `OICI` : la règle s'hérite aux fichiers et sous-répertoires créés ensuite.

/// Répertoire réservé à `SYSTEM` et aux administrateurs (S4) : `C:\ProgramData\rmm`.
pub const PRIVATE_DIR: &str = "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

/// Fichier réservé à `SYSTEM` et aux administrateurs, plus un droit de **lecture** pour un compte
/// donné par son SID (l'utilisateur connecté qui exécute un script, S11). Refuse un SID mal formé :
/// rien d'extérieur n'est injecté dans le descripteur.
pub fn private_file(reader_sid: Option<&str>) -> Result<String, InvalidSid> {
    let mut sddl = String::from("D:P(A;;FA;;;SY)(A;;FA;;;BA)");
    if let Some(sid) = reader_sid {
        if !is_valid_sid(sid) {
            return Err(InvalidSid(sid.to_owned()));
        }
        sddl.push_str(&format!("(A;;FR;;;{sid})"));
    }
    Ok(sddl)
}

/// SID textuel invalide.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("SID invalide : {0:?}")]
pub struct InvalidSid(pub String);

/// Forme `S-1-<autorité>-<sous-autorité>…`, chiffres seulement.
pub fn is_valid_sid(sid: &str) -> bool {
    let Some(rest) = sid.strip_prefix("S-1-") else {
        return false;
    };
    let parts: Vec<&str> = rest.split('-').collect();
    parts.len() >= 2
        && parts.len() <= 16
        && parts.iter().all(|part| {
            !part.is_empty() && part.len() <= 20 && part.bytes().all(|b| b.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_repertoire_prive_coupe_l_heritage_et_ne_garde_que_system_et_les_administrateurs() {
        assert!(PRIVATE_DIR.starts_with("D:P"));
        assert!(PRIVATE_DIR.contains(";;;SY)"));
        assert!(PRIVATE_DIR.contains(";;;BA)"));
        assert_eq!(PRIVATE_DIR.matches("(A;").count(), 2);
    }

    #[test]
    fn le_lecteur_du_script_n_a_que_la_lecture() {
        let sid = "S-1-5-21-3623811015-3361044348-30300820-1013";
        let sddl = private_file(Some(sid)).expect("sddl");
        assert_eq!(sddl, format!("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;{sid})"));
        assert_eq!(
            private_file(None).expect("sddl"),
            "D:P(A;;FA;;;SY)(A;;FA;;;BA)"
        );
    }

    #[test]
    fn un_sid_douteux_est_refuse() {
        for sid in [
            "",
            "S-1-5",
            "S-1-5-",
            "WD",
            "S-1-5-21)(A;;FA;;;WD",
            "S-1-5-x",
            "s-1-5-18",
        ] {
            assert_eq!(
                private_file(Some(sid)),
                Err(InvalidSid(sid.to_owned())),
                "{sid}"
            );
        }
        assert!(is_valid_sid("S-1-5-18"));
    }
}
