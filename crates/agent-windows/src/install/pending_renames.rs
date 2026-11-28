//! Renommages et suppressions différés au redémarrage (valeur `PendingFileRenameOperations` du
//! gestionnaire de session), vus du côté de l'installation.
//!
//! **Pourquoi.** `uninstall` lancé depuis `C:\Program Files\rmm\rmm-agent.exe` ne peut pas
//! supprimer le binaire qui l'exécute : il en programme la suppression au prochain redémarrage
//! (`MoveFileExW(…, NULL, MOVEFILE_DELAY_UNTIL_REBOOT)`), puis celle du dossier. Une
//! réinstallation au même chemin avant ce redémarrage serait effacée par ces suppressions (défaut
//! n° 2 de `docs/recette/retour-arriere-scm.md`). L'installation retire donc de la valeur les
//! **suppressions** qui visent le dossier d'installation ou son contenu, et seulement elles.
//!
//! **Choix.** Plutôt que de faire relancer `uninstall` depuis une copie hors du dossier (suppression
//! immédiate), l'installation nettoie : c'est le seul point par lequel tout poste repasse avant
//! d'avoir de nouveau un agent, et cela répare aussi un poste où une version antérieure de
//! `uninstall` a déjà laissé ses suppressions. La bascule de mise à jour n'a rien à faire : elle ne
//! tourne que sous un agent installé, donc après ce nettoyage, et rien d'autre dans l'agent ne
//! programme de suppression différée.
//!
//! **Format.** `REG_MULTI_SZ` lu par paires source/destination : chaînes UTF-16 terminées par un
//! zéro, liste terminée par une chaîne vide. Une destination **vide** demande la suppression de la
//! source ; une destination préfixée par `!` demande un renommage qui remplace la cible. Les chemins
//! sont des chemins NT (`\??\C:\…`) ; Windows 11 fait précéder la source d'un marqueur `*1`
//! (`*1\??\C:\…`, constaté sur la build 26300), ignoré à la comparaison. Comme une suppression
//! s'écrit avec une chaîne vide, la liste ne se découpe pas en ignorant les chaînes vides (comme
//! `wide::split_multi`) : elle se lit position par position, et la première **source** vide la
//! termine. Les chaînes sont gardées en UTF-16 brut : une entrée d'un autre logiciel est réécrite à l'identique, même invalide.

/// Valeurs du gestionnaire de session (`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager`)
/// appliquées au démarrage, dans cet ordre. `MoveFileExW` écrit dans la première ; la seconde existe
/// aussi sur les versions récentes de Windows, elle est traitée de la même façon.
pub const PENDING_VALUES: [&str; 2] = [
    "PendingFileRenameOperations",
    "PendingFileRenameOperations2",
];

/// Une opération différée : source, et destination (vide pour une suppression).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingOperation {
    pub source: Vec<u16>,
    pub destination: Vec<u16>,
}

impl PendingOperation {
    /// Suppression (destination vide).
    pub fn is_deletion(&self) -> bool {
        self.destination.is_empty()
    }

    /// Source lisible (journaux).
    pub fn source_lossy(&self) -> String {
        String::from_utf16_lossy(&self.source)
    }
}

/// Lit la valeur (unités UTF-16). `None` si elle est mal formée (source sans destination, données
/// après la fin de liste) : l'appelant la laisse alors intacte.
pub fn parse(units: &[u16]) -> Option<Vec<PendingOperation>> {
    let mut operations = Vec::new();
    let mut rest = units;
    loop {
        let (source, after_source) = next_string(rest);
        if source.is_empty() {
            // Fin de liste (ou valeur vide) : seuls des zéros peuvent suivre.
            return after_source
                .iter()
                .all(|&unit| unit == 0)
                .then_some(operations);
        }
        if after_source.is_empty() {
            // Source en fin de valeur (terminée ou non) : pas de destination.
            return None;
        }
        // Une destination non terminée en fin de valeur est acceptée : la fin de valeur la
        // termine.
        let (destination, after_destination) = next_string(after_source);
        operations.push(PendingOperation {
            source: source.to_vec(),
            destination: destination.to_vec(),
        });
        rest = after_destination;
    }
}

/// Chaîne jusqu'au prochain zéro (exclu) et reste après ce zéro ; sans zéro, toute la tranche et
/// un reste vide.
fn next_string(units: &[u16]) -> (&[u16], &[u16]) {
    match units.iter().position(|&unit| unit == 0) {
        Some(end) => (&units[..end], &units[end + 1..]),
        None => (units, &[]),
    }
}

/// Réécrit la liste : chaque chaîne suivie d'un zéro, puis le zéro de fin de liste.
pub fn encode(operations: &[PendingOperation]) -> Vec<u16> {
    let mut units = Vec::new();
    for operation in operations {
        units.extend_from_slice(&operation.source);
        units.push(0);
        units.extend_from_slice(&operation.destination);
        units.push(0);
    }
    units.push(0);
    units
}

/// Résultat du filtrage : les opérations gardées (dans leur ordre) et les suppressions retirées.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Filtered {
    pub kept: Vec<PendingOperation>,
    pub removed: Vec<PendingOperation>,
}

/// Retire les **suppressions** dont la source est `install_dir` lui-même ou un chemin sous lui ;
/// garde tout le reste à l'identique : renommages (même vers ou depuis le dossier), suppressions
/// ailleurs, entrées des autres logiciels. Comparaison insensible à la casse, marqueur `*<chiffres>` de Windows 11 et préfixes `\??\` et
/// `\\?\` ignorés, `/` lu comme `\`.
pub fn without_deletions_under(operations: Vec<PendingOperation>, install_dir: &str) -> Filtered {
    let dir = normalize(install_dir);
    let dir = dir.trim_end_matches('\\');
    let mut filtered = Filtered::default();
    for operation in operations {
        if operation.is_deletion() && is_under(&normalize(&operation.source_lossy()), dir) {
            filtered.removed.push(operation);
        } else {
            filtered.kept.push(operation);
        }
    }
    filtered
}

fn normalize(path: &str) -> String {
    // Windows 11 (constaté sur la build 26300, VM de recette ARM64) écrit les sources de
    // `MoveFileExW` précédées d'un marqueur `*<chiffres>` (`*1\??\C:\…`), que la documentation
    // de l'API ne décrit pas : on l'ignore à la comparaison, l'entrée gardée reste intacte.
    let path = path
        .strip_prefix('*')
        .map(|rest| rest.trim_start_matches(|c: char| c.is_ascii_digit()))
        .unwrap_or(path);
    let slashes = path.replace('/', "\\");
    let path = slashes
        .strip_prefix(r"\??\")
        .or_else(|| slashes.strip_prefix(r"\\?\"))
        .unwrap_or(&slashes);
    path.to_lowercase()
}

/// `path` est `dir` ou se trouve dessous (`dir\…`) : `C:\Program Files\rmm2` n'est pas sous
/// `C:\Program Files\rmm`.
fn is_under(path: &str, dir: &str) -> bool {
    if dir.is_empty() {
        return false;
    }
    let path = path.trim_end_matches('\\');
    path.strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// Octets d'une valeur de registre (petit-boutiste) vers unités UTF-16 ; `None` si la longueur
/// est impaire.
pub fn units_from_bytes(bytes: &[u8]) -> Option<Vec<u16>> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    rest.is_empty()
        .then(|| pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect())
}

/// Unités UTF-16 vers octets d'une valeur de registre (petit-boutiste).
pub fn bytes_from_units(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|unit| unit.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = r"C:\Program Files\rmm";

    fn w(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn op(source: &str, destination: &str) -> PendingOperation {
        PendingOperation {
            source: w(source),
            destination: w(destination),
        }
    }

    /// Valeur brute telle que `MoveFileExW` l'écrit : chaînes terminées par un zéro, puis le zéro
    /// de fin de liste.
    fn raw(strings: &[&str]) -> Vec<u16> {
        let mut units = Vec::new();
        for text in strings {
            units.extend(text.encode_utf16());
            units.push(0);
        }
        units.push(0);
        units
    }

    #[test]
    fn une_suppression_s_ecrit_avec_une_destination_vide() {
        let units = raw(&[r"\??\C:\Program Files\rmm\rmm-agent.exe", ""]);
        let operations = parse(&units).expect("valeur bien formée");
        assert_eq!(
            operations,
            vec![op(r"\??\C:\Program Files\rmm\rmm-agent.exe", "")]
        );
        assert!(operations[0].is_deletion());
        assert_eq!(encode(&operations), units);
    }

    #[test]
    fn l_aller_retour_garde_l_ordre_et_les_entrees_des_autres_logiciels() {
        let units = raw(&[
            r"\??\C:\Windows\Temp\autre.tmp",
            "",
            r"\??\C:\App\neuf.dll",
            r"!\??\C:\App\vieux.dll",
            r"\??\C:\Program Files\rmm\rmm-agent.exe",
            "",
            r"\??\C:\Program Files\rmm",
            "",
        ]);
        let operations = parse(&units).expect("valeur bien formée");
        assert_eq!(operations.len(), 4);
        assert_eq!(encode(&operations), units);
    }

    #[test]
    fn les_suppressions_du_dossier_rmm_sont_retirees_le_reste_est_garde() {
        let operations = vec![
            op(r"\??\C:\Windows\Temp\autre.tmp", ""),
            op(r"\??\C:\Program Files\rmm\rmm-agent.exe", ""),
            op(r"\??\C:\App\neuf.dll", r"!\??\C:\App\vieux.dll"),
            op(r"\??\C:\Program Files\rmm\rmm-agent-1.2.0.exe", ""),
            op(r"\??\C:\Program Files\rmm", ""),
        ];
        let filtered = without_deletions_under(operations, DIR);
        assert_eq!(
            filtered.kept,
            vec![
                op(r"\??\C:\Windows\Temp\autre.tmp", ""),
                op(r"\??\C:\App\neuf.dll", r"!\??\C:\App\vieux.dll"),
            ]
        );
        assert_eq!(
            filtered.removed,
            vec![
                op(r"\??\C:\Program Files\rmm\rmm-agent.exe", ""),
                op(r"\??\C:\Program Files\rmm\rmm-agent-1.2.0.exe", ""),
                op(r"\??\C:\Program Files\rmm", ""),
            ]
        );
    }

    #[test]
    fn les_renommages_touchant_le_dossier_rmm_sont_gardes() {
        let operations = vec![
            op(
                r"\??\C:\Program Files\rmm\rmm-agent.exe",
                r"\??\C:\Program Files\rmm\ancien.exe",
            ),
            op(
                r"\??\C:\Temp\x.exe",
                r"!\??\C:\Program Files\rmm\rmm-agent.exe",
            ),
        ];
        let filtered = without_deletions_under(operations.clone(), DIR);
        assert_eq!(filtered.kept, operations);
        assert!(filtered.removed.is_empty());
    }

    #[test]
    fn casse_prefixes_et_separateurs_sont_indifferents() {
        let operations = vec![
            op(r"\??\c:\PROGRAM FILES\RMM\RMM-AGENT.EXE", ""),
            op(r"C:\Program Files\rmm\rmm-agent.exe", ""),
            op(r"\\?\C:\Program Files\rmm\", ""),
            op("C:/Program Files/rmm/rmm-agent.exe", ""),
        ];
        let filtered = without_deletions_under(operations, DIR);
        assert!(filtered.kept.is_empty(), "{:?}", filtered.kept);
        assert_eq!(filtered.removed.len(), 4);
        // Dossier passé avec un séparateur final : même résultat.
        let dir_with_separator = r"C:\Program Files\rmm\";
        let again = without_deletions_under(
            vec![op(r"\??\C:\Program Files\rmm", "")],
            dir_with_separator,
        );
        assert_eq!(again.removed.len(), 1);
    }

    #[test]
    fn le_marqueur_de_windows_11_devant_la_source_est_ignore() {
        // Valeur relevée sur la VM Windows 11 après `uninstall` lancé depuis le binaire installé.
        let units = raw(&[
            r"*1\??\C:\Users\rmmadmin\rec\foreign.tmp",
            "",
            r"*1\??\C:\Program Files\rmm\rmm-agent.exe",
            "",
            r"*1\??\C:\Program Files\rmm",
            "",
        ]);
        let filtered = without_deletions_under(parse(&units).expect("bien formée"), DIR);
        assert_eq!(
            filtered.kept,
            vec![op(r"*1\??\C:\Users\rmmadmin\rec\foreign.tmp", "")]
        );
        assert_eq!(filtered.removed.len(), 2);
        assert_eq!(
            encode(&filtered.kept),
            raw(&[r"*1\??\C:\Users\rmmadmin\rec\foreign.tmp", ""])
        );
        // Autres chiffres, et marqueur seul devant un chemin DOS.
        let filtered = without_deletions_under(
            vec![
                op(r"*12\??\C:\Program Files\rmm\rmm-agent.exe", ""),
                op(r"*C:\Program Files\rmm", ""),
            ],
            DIR,
        );
        assert!(filtered.kept.is_empty(), "{:?}", filtered.kept);
    }

    #[test]
    fn un_dossier_voisin_au_nom_proche_n_est_pas_touche() {
        let operations = vec![
            op(r"\??\C:\Program Files\rmm2\x.exe", ""),
            op(r"\??\C:\Program Files\rmm-old", ""),
            op(r"\??\C:\Program Files", ""),
            op(r"\??\D:\Program Files\rmm\rmm-agent.exe", ""),
        ];
        let filtered = without_deletions_under(operations.clone(), DIR);
        assert_eq!(filtered.kept, operations);
        assert!(filtered.removed.is_empty());
    }

    #[test]
    fn une_liste_videe_par_le_filtrage_est_vide() {
        let units = raw(&[
            r"\??\C:\Program Files\rmm\rmm-agent.exe",
            "",
            r"\??\C:\Program Files\rmm",
            "",
        ]);
        let filtered = without_deletions_under(parse(&units).expect("bien formée"), DIR);
        assert!(filtered.kept.is_empty());
        assert_eq!(filtered.removed.len(), 2);
        // L'appelant supprime alors la valeur ; réécrite, elle ne serait que la fin de liste.
        assert_eq!(encode(&filtered.kept), vec![0]);
    }

    #[test]
    fn une_valeur_vide_ou_reduite_a_des_zeros_ne_contient_rien() {
        assert_eq!(parse(&[]), Some(Vec::new()));
        assert_eq!(parse(&[0]), Some(Vec::new()));
        assert_eq!(parse(&[0, 0, 0]), Some(Vec::new()));
    }

    #[test]
    fn la_fin_de_liste_peut_manquer_apres_une_suppression() {
        // `src\0\0` sans le zéro de fin de liste : la destination vide est bien lue.
        let mut units = w(r"\??\C:\Program Files\rmm\rmm-agent.exe");
        units.extend([0, 0]);
        assert_eq!(
            parse(&units),
            Some(vec![op(r"\??\C:\Program Files\rmm\rmm-agent.exe", "")])
        );
        // Renommage dont la destination n'est pas terminée par un zéro : accepté.
        let mut units = w(r"\??\C:\a");
        units.push(0);
        units.extend(w(r"\??\C:\b"));
        assert_eq!(parse(&units), Some(vec![op(r"\??\C:\a", r"\??\C:\b")]));
    }

    #[test]
    fn une_valeur_mal_formee_est_refusee() {
        // Source sans aucun zéro.
        assert_eq!(parse(&w(r"\??\C:\a")), None);
        // Source terminée, puis plus rien : pas de destination.
        let mut units = w(r"\??\C:\a");
        units.push(0);
        assert_eq!(parse(&units), None);
        // Données après la fin de liste.
        let mut units = raw(&[r"\??\C:\a", ""]);
        units.extend(w("reste"));
        assert_eq!(parse(&units), None);
    }

    #[test]
    fn une_entree_utf16_invalide_d_un_autre_logiciel_est_reecrite_a_l_identique() {
        let mut units = vec![0xD800, 0x41, 0];
        units.push(0);
        units.extend(w(r"\??\C:\Program Files\rmm\rmm-agent.exe"));
        units.extend([0, 0, 0]);
        let filtered = without_deletions_under(parse(&units).expect("bien formée"), DIR);
        assert_eq!(filtered.removed.len(), 1);
        assert_eq!(encode(&filtered.kept), vec![0xD800, 0x41, 0, 0, 0]);
    }

    #[test]
    fn octets_et_unites_font_l_aller_retour() {
        let units = raw(&[r"\??\C:\é", ""]);
        let bytes = bytes_from_units(&units);
        assert_eq!(bytes.len(), units.len() * 2);
        assert_eq!(units_from_bytes(&bytes), Some(units));
        assert_eq!(units_from_bytes(&[1, 2, 3]), None);
    }

    #[test]
    fn les_deux_valeurs_du_gestionnaire_de_session_sont_traitees() {
        assert_eq!(PENDING_VALUES[0], "PendingFileRenameOperations");
        assert_eq!(PENDING_VALUES[1], "PendingFileRenameOperations2");
    }
}
