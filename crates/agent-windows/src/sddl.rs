//! Descripteurs de sécurité au format SDDL, construits sans appel au système.
//!
//! - `D:P` : liste de contrôle d'accès **protégée** (l'héritage du parent est coupé : sous
//!   `C:\ProgramData`, il donnerait aux utilisateurs le droit de créer des fichiers) ;
//! - `SY` : `SYSTEM` ; `BA` : groupe des administrateurs ;
//! - `OICI` : la règle s'hérite aux fichiers et sous-répertoires créés ensuite ;
//! - `O:BA` : propriétaire **imposé** à la création (groupe des administrateurs). Sans lui, la
//!   stratégie « propriétaire par défaut des objets créés par les administrateurs = créateur »
//!   donnerait le répertoire au compte de l'administrateur qui installe, que le service refuserait
//!   ensuite ([`check_private_dir`]).
//!
//! Ce module porte aussi la **décision** sur un répertoire ou un fichier déjà présent
//! ([`ObjectFacts`], [`check_private_dir`], [`check_private_entry`]) : les faits sont relevés par le
//! code Windows (par handle, sans suivre les points d'analyse), la décision se teste sous Linux.

use std::path::Path;

/// Répertoire réservé à `SYSTEM` et aux administrateurs (S4) : `C:\ProgramData\rmm`.
pub const PRIVATE_DIR: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

/// Répertoire d'installation des binaires (`<Program Files>\rmm`, #16) : contrôle total pour
/// `SYSTEM` et les administrateurs, **lecture et exécution seulement** pour les utilisateurs
/// (l'icône des sessions est lancée sous leur compte depuis ce binaire). Liste protégée : rien
/// n'est hérité du parent, quel que soit le volume.
pub const INSTALL_DIR: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

/// SID de `SYSTEM` (compte du service).
pub const SYSTEM_SID: &str = "S-1-5-18";
/// SID du groupe local des administrateurs.
pub const ADMINISTRATORS_SID: &str = "S-1-5-32-544";

/// Propriétaire acceptable pour un objet du répertoire de l'agent : `SYSTEM` ou les
/// administrateurs. Tout autre propriétaire garde un droit implicite de modifier la liste de
/// contrôle d'accès (`WRITE_DAC`), donc de se redonner l'accès après coup.
pub fn is_trusted_owner(sid: &str) -> bool {
    sid == SYSTEM_SID || sid == ADMINISTRATORS_SID
}

/// Faits relevés sur un objet du système de fichiers, **sans suivre** un point d'analyse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectFacts {
    pub directory: bool,
    /// Jonction, lien symbolique ou autre point d'analyse (`FILE_ATTRIBUTE_REPARSE_POINT`).
    pub reparse_point: bool,
    /// SID textuel du propriétaire.
    pub owner_sid: String,
}

/// Objet préexistant auquel l'agent refuse de faire confiance.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UntrustedObject {
    #[error(
        "{path} est un point d'analyse (jonction ou lien symbolique) : refusé ; supprimez-le \
         après vérification"
    )]
    ReparsePoint { path: String },
    #[error("{path} n'est pas un répertoire : refusé ; supprimez-le après vérification")]
    NotADirectory { path: String },
    #[error(
        "{path} appartient à {owner}, ni SYSTEM ni Administrateurs : refusé (emplacement préparé \
         par un autre compte ?) ; après vérification, supprimez-le ou reprenez-le \
         (takeown /F \"{path}\" /A /R puis icacls \"{path}\" /reset /T)"
    )]
    UntrustedOwner { path: String, owner: String },
}

/// Un répertoire privé déjà présent n'est utilisé que s'il est un vrai répertoire (pas un point
/// d'analyse) appartenant à `SYSTEM` ou aux administrateurs. Il n'est **jamais repris** : un
/// autre propriétaire signifie qu'un autre compte a choisi cet emplacement, et ce qu'il contient
/// (configuration, clé du serveur) n'est pas digne de confiance. Une réinstallation légitime
/// trouve un répertoire créé par l'installeur (propriétaire `Administrateurs`) et passe.
pub fn check_private_dir(path: &Path, facts: &ObjectFacts) -> Result<(), UntrustedObject> {
    check_private_entry(path, facts)?;
    if !facts.directory {
        return Err(UntrustedObject::NotADirectory {
            path: path.display().to_string(),
        });
    }
    Ok(())
}

/// Contenu d'un répertoire privé (fichier ou sous-répertoire) : ni point d'analyse, ni autre
/// propriétaire que `SYSTEM` ou les administrateurs.
pub fn check_private_entry(path: &Path, facts: &ObjectFacts) -> Result<(), UntrustedObject> {
    let path = path.display().to_string();
    if facts.reparse_point {
        return Err(UntrustedObject::ReparsePoint { path });
    }
    if !is_trusted_owner(&facts.owner_sid) {
        return Err(UntrustedObject::UntrustedOwner {
            path,
            owner: facts.owner_sid.clone(),
        });
    }
    Ok(())
}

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
        assert!(PRIVATE_DIR.starts_with("O:BAD:P("));
        assert!(PRIVATE_DIR.contains(";;;SY)"));
        assert!(PRIVATE_DIR.contains(";;;BA)"));
        assert_eq!(PRIVATE_DIR.matches("(A;").count(), 2);
    }

    #[test]
    fn le_repertoire_d_installation_n_ouvre_aux_utilisateurs_que_lecture_et_execution() {
        assert!(INSTALL_DIR.starts_with("O:BAD:P("), "liste protégée");
        assert!(INSTALL_DIR.contains("(A;OICI;FA;;;SY)"));
        assert!(INSTALL_DIR.contains("(A;OICI;FA;;;BA)"));
        // FILE_GENERIC_READ | FILE_GENERIC_EXECUTE : ni écriture, ni ajout, ni WRITE_DAC.
        assert!(INSTALL_DIR.contains("(A;OICI;0x1200a9;;;BU)"));
        let rights: u32 = 0x0012_00a9;
        for forbidden in [0x2_u32, 0x4, 0x10, 0x100, 0x4_0000, 0x8_0000, 0x1_0000] {
            assert_eq!(rights & forbidden, 0, "{forbidden:#x}");
        }
        assert_eq!(INSTALL_DIR.matches("(A;").count(), 3);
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

    fn facts(directory: bool, reparse_point: bool, owner_sid: &str) -> ObjectFacts {
        ObjectFacts {
            directory,
            reparse_point,
            owner_sid: owner_sid.to_owned(),
        }
    }

    const USER: &str = "S-1-5-21-3623811015-3361044348-30300820-1013";

    #[test]
    fn seuls_system_et_les_administrateurs_sont_des_proprietaires_acceptables() {
        assert!(is_trusted_owner(SYSTEM_SID));
        assert!(is_trusted_owner(ADMINISTRATORS_SID));
        for sid in [
            USER,
            "S-1-5-32-545",
            "S-1-1-0",
            "S-1-5-11",
            "S-1-3-0",
            "",
            "s-1-5-18",
            "S-1-5-18-1",
        ] {
            assert!(!is_trusted_owner(sid), "{sid}");
        }
    }

    #[test]
    fn un_repertoire_de_system_ou_des_administrateurs_est_accepte() {
        let path = Path::new(r"C:\ProgramData\rmm");
        assert_eq!(
            check_private_dir(path, &facts(true, false, ADMINISTRATORS_SID)),
            Ok(())
        );
        assert_eq!(
            check_private_dir(path, &facts(true, false, SYSTEM_SID)),
            Ok(())
        );
    }

    #[test]
    fn un_repertoire_prepare_par_un_utilisateur_est_refuse_avec_la_marche_a_suivre() {
        let path = Path::new(r"C:\ProgramData\rmm");
        let error = check_private_dir(path, &facts(true, false, USER)).expect_err("refus");
        assert_eq!(
            error,
            UntrustedObject::UntrustedOwner {
                path: path.display().to_string(),
                owner: USER.to_owned(),
            }
        );
        let message = error.to_string();
        assert!(message.contains(USER), "{message}");
        assert!(message.contains("takeown"), "{message}");
    }

    #[test]
    fn un_point_d_analyse_est_refuse_quel_que_soit_son_proprietaire() {
        let path = Path::new(r"C:\ProgramData\rmm\logs");
        for owner in [ADMINISTRATORS_SID, SYSTEM_SID, USER] {
            assert!(matches!(
                check_private_dir(path, &facts(true, true, owner)),
                Err(UntrustedObject::ReparsePoint { .. })
            ));
            assert!(matches!(
                check_private_entry(path, &facts(false, true, owner)),
                Err(UntrustedObject::ReparsePoint { .. })
            ));
        }
    }

    #[test]
    fn un_fichier_a_la_place_du_repertoire_est_refuse() {
        let path = Path::new(r"C:\ProgramData\rmm\jobs");
        assert!(matches!(
            check_private_dir(path, &facts(false, false, SYSTEM_SID)),
            Err(UntrustedObject::NotADirectory { .. })
        ));
    }

    #[test]
    fn le_contenu_du_repertoire_suit_la_meme_regle_de_proprietaire() {
        let path = Path::new(r"C:\ProgramData\rmm\server.pub");
        assert_eq!(
            check_private_entry(path, &facts(false, false, SYSTEM_SID)),
            Ok(())
        );
        assert!(matches!(
            check_private_entry(path, &facts(false, false, USER)),
            Err(UntrustedObject::UntrustedOwner { .. })
        ));
    }
}
