//! Bloc d'environnement d'un script qui reçoit des paramètres (ADR 0029).
//!
//! Les paramètres d'un `RunCommand` deviennent des variables d'environnement de l'interpréteur,
//! jamais des arguments de sa ligne de commande (S11). Le bloc passé à `CreateProcess*W`
//! (`CREATE_UNICODE_ENVIRONMENT`) est celui du compte qui exécute (service ou utilisateur connecté),
//! complété des paramètres : une variable du même nom, **sans tenir compte de la casse** comme
//! Windows, est remplacée et jamais dupliquée.
//!
//! Calcul pur, vérifié hors Windows ; `native` lit le bloc de départ.

use rmm_protocol::command::ScriptParameter;

/// Entrées `nom=valeur` d'un bloc d'environnement UTF-16 (`a=1\0b=2\0\0`). S'arrête à la première
/// entrée vide (fin du bloc) ou à la fin de la tranche.
pub fn split_block(block: &[u16]) -> Vec<Vec<u16>> {
    block
        .split(|&unit| unit == 0)
        .take_while(|entry| !entry.is_empty())
        .map(<[u16]>::to_vec)
        .collect()
}

/// Nom d'une entrée, en majuscules : ce qui précède le premier `=`, hors `=` de tête (les
/// variables cachées `=C:=C:\…` de `cmd` commencent par `=`).
fn entry_key(entry: &[u16]) -> String {
    let start = usize::from(entry.first() == Some(&u16::from(b'=')));
    let end = entry[start..]
        .iter()
        .position(|&unit| unit == u16::from(b'='))
        .map_or(entry.len(), |at| start + at);
    String::from_utf16_lossy(&entry[..end]).to_uppercase()
}

/// Bloc `base` complété des `parameters` (qui remplacent les variables de même nom), trié par nom
/// sans tenir compte de la casse, terminé par deux zéros.
pub fn merge_block(base: Vec<Vec<u16>>, parameters: &[ScriptParameter]) -> Vec<u16> {
    let names: Vec<String> = parameters
        .iter()
        .map(|parameter| parameter.name.to_uppercase())
        .collect();
    let mut entries: Vec<Vec<u16>> = base
        .into_iter()
        .filter(|entry| !names.contains(&entry_key(entry)))
        .collect();
    entries.extend(parameters.iter().map(|parameter| {
        format!("{}={}", parameter.name, parameter.value.expose())
            .encode_utf16()
            .collect()
    }));
    entries.sort_by_cached_key(|entry| entry_key(entry));
    let mut block = Vec::with_capacity(entries.iter().map(|e| e.len() + 1).sum::<usize>() + 1);
    for entry in entries {
        block.extend_from_slice(&entry);
        block.push(0);
    }
    if block.is_empty() {
        // Bloc vide : deux zéros quand même.
        block.push(0);
    }
    block.push(0);
    block
}

#[cfg(test)]
mod tests {
    use rmm_protocol::command::ParameterValue;

    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn entries(block: &[u16]) -> Vec<String> {
        split_block(block)
            .iter()
            .map(|entry| String::from_utf16_lossy(entry))
            .collect()
    }

    fn parameter(name: &str, value: &str) -> ScriptParameter {
        ScriptParameter {
            name: name.into(),
            value: ParameterValue::new(value),
        }
    }

    #[test]
    fn le_bloc_se_decoupe_jusqu_a_l_entree_vide() {
        let mut block = wide("A=1\0=C:=C:\\\0b=x=y\0\0reste=ignoré\0");
        block.push(0);
        assert_eq!(entries(&block), ["A=1", "=C:=C:\\", "b=x=y"]);
        assert!(split_block(&[0, 0]).is_empty());
        assert!(split_block(&[]).is_empty());
    }

    #[test]
    fn un_parametre_remplace_la_variable_de_meme_nom_quelle_qu_en_soit_la_casse() {
        let base = split_block(&wide("Path=C:\\Windows\0dry_run=0\0=C:=C:\\\0Zeta=z\0\0"));
        let block = merge_block(
            base,
            &[parameter("DRY_RUN", "1"), parameter("Wifi_Key", "a=b c")],
        );
        assert_eq!(
            entries(&block),
            [
                "=C:=C:\\",
                "DRY_RUN=1",
                "Path=C:\\Windows",
                "Wifi_Key=a=b c",
                "Zeta=z"
            ]
        );
        assert_eq!(&block[block.len() - 2..], &[0, 0], "terminé par deux zéros");
    }

    #[test]
    fn un_bloc_vide_reste_bien_termine() {
        assert_eq!(merge_block(Vec::new(), &[]), vec![0, 0]);
        let block = merge_block(Vec::new(), &[parameter("A", "")]);
        assert_eq!(block, wide("A=\0\0"));
    }
}
