//! Ressource VERSIONINFO de `rmm-agent.exe` (issue #154) : onglet *Propriétés › Détails* de Windows
//! (version, éditeur, description), lue aussi par l'inventaire et les antivirus.
//!
//! Partagé entre `build.rs` (qui écrit le script `.rc`, le compile avec `llvm-rc` et lie la ressource
//! au binaire, donc AVANT la signature) et les tests de ce crate, qui tournent sous Linux.
//!
//! Le script est autonome : aucun `#include` (constantes numériques de `winver.h` écrites en clair),
//! pour que `llvm-rc` le compile sans préprocesseur ni en-têtes du Windows SDK. ASCII seulement.

/// Éditeur : le même que le signataire Authenticode (`CN=PULSE MyIT`, ADR 0032).
pub const COMPANY_NAME: &str = "PULSE MyIT";
/// Nom du produit, celui de l'application Android (« Pulse RMM »).
pub const PRODUCT_NAME: &str = "Pulse RMM";
/// Description du fichier (colonne « Description » du gestionnaire des tâches).
pub const FILE_DESCRIPTION: &str = "Pulse RMM Agent";
/// Nom sous lequel la chaîne de construction livre le binaire (`build/agent-windows/Dockerfile`).
pub const ORIGINAL_FILENAME: &str = "rmm-agent.exe";
pub const INTERNAL_NAME: &str = "rmm-agent";
pub const LEGAL_COPYRIGHT: &str = "Copyright (C) PULSE MyIT";

/// Version numérique `FILEVERSION` / `PRODUCTVERSION` (quatre entiers de 16 bits) tirée d'une version
/// SemVer : `major.minor.patch`, quatrième composant à 0. Le suffixe (`-recette.<horodatage>`) et les
/// métadonnées (`+…`) n'y entrent pas : ils restent dans les chaînes `FileVersion` / `ProductVersion`.
pub fn numeric_version(version: &str) -> Result<[u16; 4], String> {
    let core = version
        .split(['-', '+'])
        .next()
        .ok_or_else(|| format!("version vide : « {version} »"))?;
    let parts: Vec<&str> = core.split('.').collect();
    let [major, minor, patch] = parts.as_slice() else {
        return Err(format!("version « {version} » : major.minor.patch attendu"));
    };
    let parse = |part: &str| {
        part.parse::<u16>().map_err(|e| {
            format!("version « {version} » : composant « {part} » hors de 0..=65535 ({e})")
        })
    };
    Ok([parse(major)?, parse(minor)?, parse(patch)?, 0])
}

/// Script `.rc` de la ressource VERSIONINFO (identifiant 1) pour la version du crate.
pub fn resource_script(version: &str) -> Result<String, String> {
    // La version est recopiée entre guillemets : on refuse tout caractère qui sortirait de la chaîne
    // (Cargo n'en produit pas, mais le script ne doit jamais dépendre de cette hypothèse).
    if version.is_empty()
        || !version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
    {
        return Err(format!(
            "version « {version} » : caractère refusé dans la ressource"
        ));
    }
    let [a, b, c, d] = numeric_version(version)?;
    // VS_FF_PRERELEASE (0x2) pour une version à suffixe (binaire de recette).
    let flags = if version.contains('-') { "0x2" } else { "0x0" };
    let strings = [
        ("CompanyName", COMPANY_NAME),
        ("FileDescription", FILE_DESCRIPTION),
        ("FileVersion", version),
        ("InternalName", INTERNAL_NAME),
        ("LegalCopyright", LEGAL_COPYRIGHT),
        ("OriginalFilename", ORIGINAL_FILENAME),
        ("ProductName", PRODUCT_NAME),
        ("ProductVersion", version),
    ];
    let values: String = strings
        .iter()
        .map(|(key, value)| format!("            VALUE \"{key}\", \"{value}\"\n"))
        .collect();
    // FILEOS 0x40004 = VOS_NT_WINDOWS32 ; FILETYPE 0x1 = VFT_APP ; bloc 040904B0 = anglais (États-Unis),
    // Unicode (1200), repris par VarFileInfo/Translation.
    Ok(format!(
        "1 VERSIONINFO\n\
         FILEVERSION {a},{b},{c},{d}\n\
         PRODUCTVERSION {a},{b},{c},{d}\n\
         FILEFLAGSMASK 0x3F\n\
         FILEFLAGS {flags}\n\
         FILEOS 0x40004\n\
         FILETYPE 0x1\n\
         FILESUBTYPE 0x0\n\
         BEGIN\n\
         \x20   BLOCK \"StringFileInfo\"\n\
         \x20   BEGIN\n\
         \x20       BLOCK \"040904B0\"\n\
         \x20       BEGIN\n\
         {values}\
         \x20       END\n\
         \x20   END\n\
         \x20   BLOCK \"VarFileInfo\"\n\
         \x20   BEGIN\n\
         \x20       VALUE \"Translation\", 0x409, 1200\n\
         \x20   END\n\
         END\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_version_of_release_and_recette() {
        assert_eq!(numeric_version("0.11.0"), Ok([0, 11, 0, 0]));
        assert_eq!(
            numeric_version("0.11.1-recette.20261210T101500"),
            Ok([0, 11, 1, 0])
        );
        assert_eq!(numeric_version("1.2.3+build.5"), Ok([1, 2, 3, 0]));
    }

    #[test]
    fn numeric_version_refuses_malformed() {
        assert!(numeric_version("0.11").is_err());
        assert!(numeric_version("0.11.0.4").is_err());
        assert!(numeric_version("0.70000.0").is_err());
        assert!(numeric_version("a.b.c").is_err());
    }

    #[test]
    fn script_carries_version_and_publisher() {
        let script = resource_script("0.11.0").expect("script");
        assert!(script.starts_with("1 VERSIONINFO\n"));
        assert!(script.contains("FILEVERSION 0,11,0,0\n"));
        assert!(script.contains("PRODUCTVERSION 0,11,0,0\n"));
        assert!(script.contains("FILEFLAGS 0x0\n"));
        assert!(script.contains("VALUE \"CompanyName\", \"PULSE MyIT\"\n"));
        assert!(script.contains("VALUE \"ProductName\", \"Pulse RMM\"\n"));
        assert!(script.contains("VALUE \"FileDescription\", \"Pulse RMM Agent\"\n"));
        assert!(script.contains("VALUE \"FileVersion\", \"0.11.0\"\n"));
        assert!(script.contains("VALUE \"ProductVersion\", \"0.11.0\"\n"));
        assert!(script.contains("VALUE \"OriginalFilename\", \"rmm-agent.exe\"\n"));
        assert!(script.contains("VALUE \"Translation\", 0x409, 1200\n"));
        // Autonome et ASCII : compilable par `llvm-rc -no-preprocess`, sans en-tête du SDK.
        assert!(!script.contains("#include"));
        assert!(script.is_ascii());
        assert_eq!(script.matches("BEGIN").count(), 4);
        assert_eq!(script.matches("END\n").count(), 4);
    }

    #[test]
    fn recette_version_is_prerelease() {
        let script = resource_script("0.11.1-recette.20261210T101500").expect("script");
        assert!(script.contains("FILEVERSION 0,11,1,0\n"));
        assert!(script.contains("FILEFLAGS 0x2\n"));
        assert!(script.contains("VALUE \"FileVersion\", \"0.11.1-recette.20261210T101500\"\n"));
    }

    #[test]
    fn script_refuses_unsafe_version() {
        assert!(resource_script("0.11.0\" BEGIN").is_err());
        assert!(resource_script("").is_err());
    }
}
