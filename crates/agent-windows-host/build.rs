//! Ressource VERSIONINFO de `rmm-agent.exe` (issue #154), liée au binaire à la compilation, donc
//! AVANT la signature Azure Artifact Signing (`build/agent-windows/finalize.sh`) : la signature couvre
//! l'exe final.
//!
//! Pour une cible Windows seulement (`CARGO_CFG_TARGET_OS`, la cible et non l'hôte) : ailleurs
//! (`cargo test` sous Linux), rien. Le script `.rc` (`src/versioninfo.rs`) est compilé par `llvm-rc`
//! (LLVM de l'image de construction, `build/agent-windows/Dockerfile`), sans préprocesseur ; un autre
//! compilateur de ressources compatible se désigne par la variable `RMM_AGENT_RC`. Sans compilateur,
//! la construction pour Windows ÉCHOUE : jamais d'exe livré sans sa ressource. Aucune dépendance
//! ajoutée : `lld-link` (et `link.exe`) acceptent directement le `.res` en entrée.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[path = "src/versioninfo.rs"]
mod versioninfo;

const RC_FILE: &str = "rmm-agent.rc";
const RES_FILE: &str = "rmm-agent.res";

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/versioninfo.rs");
    println!("cargo:rerun-if-env-changed=RMM_AGENT_RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    let version = env::var("CARGO_PKG_VERSION").map_err(|e| format!("CARGO_PKG_VERSION : {e}"))?;
    let script = versioninfo::resource_script(&version)?;
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR absent")?);
    fs::write(out_dir.join(RC_FILE), script)
        .map_err(|e| format!("écriture de {RC_FILE} dans {} : {e}", out_dir.display()))?;

    // Noms relatifs dans OUT_DIR : un chemin absolu « /… » pourrait être lu comme une option.
    let rc = env::var("RMM_AGENT_RC").unwrap_or_else(|_| "llvm-rc".to_owned());
    let status = Command::new(&rc)
        .current_dir(&out_dir)
        .args(["-no-preprocess", "-fo", RES_FILE, RC_FILE])
        .status()
        .map_err(|e| {
            format!(
                "compilateur de ressources « {rc} » introuvable ({e}) : installer llvm-rc ou \
                 désigner un compilateur compatible par RMM_AGENT_RC"
            )
        })?;
    if !status.success() {
        return Err(format!("« {rc} » a échoué sur {RC_FILE} ({status})"));
    }
    println!(
        "cargo:rustc-link-arg-bins={}",
        out_dir.join(RES_FILE).display()
    );
    Ok(())
}
