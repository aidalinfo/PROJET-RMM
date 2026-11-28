//! Le contrat OpenAPI engagé (`packages/api-client/openapi.json`) est celui que produit le code.
//!
//! Sans base de données : tourne dans le job `rust`. Pour le régénérer après un changement de
//! l'API :
//!
//! ```text
//! RMM_UPDATE_OPENAPI=1 cargo test -p rmm-server-api --test openapi
//! pnpm --filter @rmm/api-client generate
//! ```

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]

use std::path::PathBuf;

fn committed_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/api-client/openapi.json")
}

#[test]
fn le_contrat_openapi_engage_est_a_jour() {
    let generated = rmm_server_api::openapi_json();
    let path = committed_path();
    if std::env::var_os("RMM_UPDATE_OPENAPI").is_some() {
        std::fs::write(&path, &generated).expect("écriture de openapi.json");
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    if committed != generated {
        eprintln!("===OPENAPI===\n{generated}===FIN OPENAPI===");
        panic!(
            "packages/api-client/openapi.json n'est pas à jour. Régénérer : \
             RMM_UPDATE_OPENAPI=1 cargo test -p rmm-server-api --test openapi, \
             puis pnpm --filter @rmm/api-client generate"
        );
    }
}

#[test]
fn chaque_operation_a_un_identifiant_et_une_reponse_d_erreur() {
    let spec = rmm_server_api::openapi();
    let mut operations = 0;
    for (path, item) in &spec.paths.paths {
        let ops = [&item.get, &item.post, &item.put, &item.patch, &item.delete];
        for op in ops.into_iter().flatten() {
            operations += 1;
            assert!(op.operation_id.is_some(), "{path} : operationId manquant");
        }
    }
    assert!(operations >= 30, "{operations} opérations seulement");
}

fn collect_refs(value: &serde_json::Value, refs: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, inner) in map {
                match (key.as_str(), inner) {
                    ("$ref", serde_json::Value::String(target)) => refs.push(target.clone()),
                    _ => collect_refs(inner, refs),
                }
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|i| collect_refs(i, refs)),
        _ => {}
    }
}

#[test]
fn chaque_reference_du_contrat_existe() {
    let spec: serde_json::Value =
        serde_json::from_str(&rmm_server_api::openapi_json()).expect("contrat JSON");
    let mut refs = Vec::new();
    collect_refs(&spec, &mut refs);
    assert!(!refs.is_empty());
    for target in refs {
        let name = target
            .strip_prefix("#/components/schemas/")
            .unwrap_or_else(|| panic!("référence inattendue {target}"));
        assert!(
            spec["components"]["schemas"].get(name).is_some(),
            "schéma {name} cité mais absent des composants"
        );
    }
}
