//! Reprise du fichier temporaire d'un transfert de fichiers (issue #11 ;
//! `docs/adr/0008-transfert-de-fichiers.md`).
//!
//! Le temporaire `.rmm-<transfert>.part` d'un envoi interrompu est rouvert en écriture par `SYSTEM`,
//! dans un répertoire que l'utilisateur du poste possède parfois. Celui-ci peut l'avoir remplacé par
//! un lien physique vers un autre fichier : l'objet ouvert est donc contrôlé **sur son handle**,
//! avant toute modification.

/// Faits relevés sur le handle d'un fichier (`GetFileInformationByHandle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFacts {
    pub directory: bool,
    /// Lien symbolique, jonction ou autre point d'analyse.
    pub reparse_point: bool,
    /// Nombre de noms (liens physiques).
    pub links: u32,
    pub volume: u32,
    pub index: u64,
}

/// Numéro rendu quand l'identifiant du fichier ne tient pas sur 64 bits (ReFS).
const UNKNOWN_INDEX: u64 = u64::MAX;

/// `true` si l'objet ouvert (`opened`) est un fichier ordinaire dont le nom demandé, rouvert ensuite
/// (`named`), est le seul nom.
///
/// Ces faits ne prouvent quelque chose que si aucun nom ne peut être retiré entre les ouvertures et
/// les relevés : c'est le partage demandé par `open_sole` qui l'assure, pas cette comparaison.
pub fn is_sole_name(opened: &FileFacts, named: &FileFacts) -> bool {
    let ordinary = |facts: &FileFacts| !facts.directory && !facts.reparse_point && facts.links == 1;
    ordinary(opened)
        && ordinary(named)
        && opened.index != UNKNOWN_INDEX
        && (opened.volume, opened.index) == (named.volume, named.index)
}

/// Rouvre `part` en lecture et écriture sans suivre de point d'analyse final ; `None` si ce n'est
/// pas un fichier ordinaire dont `part` est le seul nom. Ne modifie jamais le fichier ouvert.
///
/// Le fichier est ouvert **sans partage de suppression** : tant qu'il l'est, aucun de ses noms ne
/// peut être retiré ni renommé, et l'ouverture échoue si un handle de suppression existe déjà. Un
/// lien physique vers un autre fichier garde donc ses deux noms pendant le contrôle. L'appelant doit
/// fermer le fichier avant de le renommer ou de le supprimer.
#[cfg(windows)]
pub fn open_sole(part: &std::path::Path) -> std::io::Result<Option<std::fs::File>> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ, FILE_SHARE_WRITE,
    };

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(part)?;
    // Partage par défaut (lecture, écriture, suppression), compatible avec le handle ci-dessus.
    // `FILE_FLAG_BACKUP_SEMANTICS` : un répertoire posé entre-temps s'ouvre, et se refuse.
    let named = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).0)
        .open(part)?;
    Ok(is_sole_name(&facts(&file)?, &facts(&named)?).then_some(file))
}

#[cfg(windows)]
fn facts(file: &std::fs::File) -> std::io::Result<FileFacts> {
    use std::os::windows::io::AsRawHandle;

    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        GetFileInformationByHandle,
    };

    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY : handle ouvert pendant l'appel ; sortie locale.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut information) }
        .map_err(|error| std::io::Error::other(error.message()))?;
    let attributes = information.dwFileAttributes;
    Ok(FileFacts {
        directory: attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
        reparse_point: attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0,
        links: information.nNumberOfLinks,
        volume: information.dwVolumeSerialNumber,
        index: (u64::from(information.nFileIndexHigh) << 32) | u64::from(information.nFileIndexLow),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PART: FileFacts = FileFacts {
        directory: false,
        reparse_point: false,
        links: 1,
        volume: 7,
        index: 42,
    };

    #[test]
    fn seul_un_fichier_ordinaire_au_nom_unique_est_repris() {
        assert!(is_sole_name(&PART, &PART));

        let linked = FileFacts { links: 2, ..PART };
        assert!(!is_sole_name(&linked, &linked), "lien physique");
        assert!(!is_sole_name(&PART, &linked), "lien ajouté entre-temps");
        let removed = FileFacts { links: 0, ..PART };
        assert!(!is_sole_name(&removed, &PART), "nom retiré");

        let other = FileFacts { index: 43, ..PART };
        assert!(!is_sole_name(&PART, &other), "nom remplacé");
        let elsewhere = FileFacts { volume: 8, ..PART };
        assert!(!is_sole_name(&PART, &elsewhere), "autre volume");

        let reparse = FileFacts {
            reparse_point: true,
            ..PART
        };
        assert!(!is_sole_name(&reparse, &reparse), "point d'analyse");
        let directory = FileFacts {
            directory: true,
            ..PART
        };
        assert!(!is_sole_name(&directory, &directory), "répertoire");
        let unknown = FileFacts {
            index: UNKNOWN_INDEX,
            ..PART
        };
        assert!(!is_sole_name(&unknown, &unknown), "identité inconnue");
    }

    /// Sur un vrai Windows seulement (la CI compile ce test sans le lancer).
    #[cfg(windows)]
    #[test]
    fn un_lien_physique_n_est_pas_rouvert() {
        let dir = tempfile::tempdir().expect("répertoire temporaire");
        let victim = dir.path().join("victime");
        let part = dir.path().join("part");
        std::fs::write(&victim, b"contenu").expect("victime");
        assert!(open_sole(&victim).expect("contrôle").is_some());
        std::fs::hard_link(&victim, &part).expect("lien physique");
        assert!(open_sole(&part).expect("contrôle").is_none());
        assert_eq!(std::fs::read(&victim).expect("victime"), b"contenu");
    }

    /// Sur un vrai Windows seulement : le nom ne peut pas disparaître pendant le contrôle.
    #[cfg(windows)]
    #[test]
    fn le_nom_ne_se_retire_pas_tant_que_le_fichier_est_ouvert() {
        let dir = tempfile::tempdir().expect("répertoire temporaire");
        let part = dir.path().join("part");
        std::fs::write(&part, b"contenu").expect("temporaire");
        let file = open_sole(&part).expect("contrôle").expect("nom unique");
        assert!(std::fs::remove_file(&part).is_err(), "suppression refusée");
        assert!(std::fs::rename(&part, dir.path().join("autre")).is_err());
        drop(file);
        std::fs::remove_file(&part).expect("suppression après fermeture");
    }
}
