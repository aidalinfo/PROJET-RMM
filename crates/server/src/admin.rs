//! Administration de l'instance en ligne de commande (sous-commandes de `rmm-server`, exécutées sur
//! le serveur avec la même configuration que lui).
//!
//! - `transfer-machine` : change une machine d'organisation (C4), opération explicite et auditée
//!   dans les deux organisations ([`Database::transfer_machine`]). Aucune route de l'API ne
//!   l'expose : elle exige d'agir dans deux organisations à la fois, ce qu'aucun jeton de la
//!   console ne porte (une organisation active par jeton, C1).
//!
//! - `record-backup` : déclare une sauvegarde réussie au journal de l'instance
//!   ([`Database::record_backup`], action `instance.backup`), d'où l'écran « Serveur » de la
//!   console lit la dernière. Appelée par `deploy/backup/sauvegarder.sh` (meilleur effort : un échec
//!   n'invalide pas la sauvegarde).
//!
//! - `purge-retention --dry-run` : calcule le passage des purges de conservation (historique,
//!   organisations résiliées dont l'échéance est passée, issue #234), le même que celui du
//!   planificateur, et journalise ce qui serait supprimé, **sans rien supprimer**. La purge réelle
//!   est faite par le planificateur seul (au démarrage puis toutes les heures), qui tient le dépôt
//!   des fichiers de paquets.
//!
//! Les arguments ne portent que des identifiants, jamais de secret (S11) : la base est désignée par
//! `DATABASE_URL`, comme pour le serveur.

use rmm_server_core::repo::instance::BackupRecord;
use rmm_server_core::repo::retention::PurgeMode;
use rmm_server_core::{Database, GroupId, MachineId, OrgId, OrgScope, ServerConfig};
use rmm_server_tasks::{Conservation, ConservationReport};
use uuid::Uuid;

/// Acteur écrit au journal d'audit des deux organisations (`system:cli`).
pub const CLI_ACTOR: &str = "cli";

/// Aide de la sous-commande `transfer-machine`.
pub const TRANSFER_USAGE: &str = "usage : rmm-server transfer-machine --machine <uuid> \
--from-org <organisation> --to-org <organisation> --group <uuid>

  Change une machine d'organisation (C4). La machine doit avoir été désactivée dans son
  organisation d'origine (sa session est alors coupée et sa reconnexion refusée) ; elle arrive
  désactivée dans le groupe <uuid> de l'organisation cible, où elle se réactive depuis la console.
  L'opération est inscrite au journal d'audit des deux organisations (machine.transfer_out,
  machine.transfer_in), acteur system:cli. Base : DATABASE_URL.
";

/// Aide de la sous-commande `record-backup`.
pub const BACKUP_USAGE: &str = "usage : rmm-server record-backup --name <rmm-AAAAMMJJThhmmssZ> \
[--size-bytes <octets>] [--packages <nombre>]

  Déclare une sauvegarde réussie au journal de l'instance (instance.backup, acteur system:backup) :
  l'écran « Serveur » de la console en affiche la date. Appelée par deploy/backup/sauvegarder.sh
  une fois la sauvegarde complète. Base : DATABASE_URL.
";

/// Aide de la sous-commande `purge-retention`.
pub const PURGE_USAGE: &str = "usage : rmm-server purge-retention --dry-run

  Mode test des purges de conservation : calcule le passage que fait le planificateur (au
  démarrage puis toutes les heures) et journalise ce qui serait supprimé, SANS RIEN SUPPRIMER :
  historique plus vieux que RMM_AUDIT_RETENTION_DAYS (365 jours par défaut), puis données du parc
  des organisations résiliées dont l'échéance est passée (fin de contrat + RMM_CONTRACT_PURGE_DAYS,
  posée par la console). Le bilan est affiché et écrit au journal de l'instance
  (instance.retention.purge, dry_run) s'il y a quelque chose. La purge réelle est faite par le
  planificateur seul ; RMM_RETENTION_DRY_RUN=true le met lui aussi en mode test. Les données de
  facturation (schéma auth) ne sont jamais lues ni supprimées par rmm-server. Base : DATABASE_URL.
";

/// Lit les arguments de `purge-retention` : `--dry-run` est exigé (la purge réelle appartient au
/// planificateur).
pub fn parse_purge_args(args: &[String]) -> Result<(), AdminError> {
    match args {
        [flag] if flag == "--dry-run" => Ok(()),
        [] => Err(AdminError::Usage(
            "--dry-run attendu : la purge réelle est faite par le planificateur du serveur".into(),
        )),
        [flag] => Err(AdminError::Usage(format!("argument inconnu : {flag}"))),
        _ => Err(AdminError::Usage(
            "un seul argument attendu : --dry-run".into(),
        )),
    }
}

/// Transfert demandé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferRequest {
    pub machine: MachineId,
    pub from: OrgId,
    pub to: OrgId,
    pub group: GroupId,
}

/// Échec d'une commande d'administration. Les messages ne citent que des identifiants.
#[derive(Debug, thiserror::Error)]
pub enum AdminError {
    /// Arguments invalides : l'aide est à réafficher.
    #[error("{0}")]
    Usage(String),
    /// La machine est encore active : sa session ouverte resterait rattachée à l'organisation
    /// d'origine.
    #[error(
        "la machine {0} est active : désactivez-la d'abord dans son organisation (sa session est \
         coupée), transférez-la, puis réactivez-la dans l'organisation cible"
    )]
    MachineEnabled(MachineId),
    #[error(
        "machine introuvable dans l'organisation d'origine, ou groupe introuvable dans \
         l'organisation cible"
    )]
    NotFound,
    #[error("base de données : {0}")]
    Database(rmm_server_core::Error),
}

impl From<rmm_server_core::Error> for AdminError {
    fn from(error: rmm_server_core::Error) -> Self {
        match error {
            rmm_server_core::Error::NotFound => Self::NotFound,
            rmm_server_core::Error::Invalid(reason) => Self::Usage(reason),
            other => Self::Database(other),
        }
    }
}

/// Lit les arguments de `transfer-machine` (ceux qui suivent le nom de la sous-commande).
pub fn parse_transfer_args(args: &[String]) -> Result<TransferRequest, AdminError> {
    let (mut machine, mut from, mut to, mut group) = (None, None, None, None);
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let slot = match flag.as_str() {
            "--machine" => &mut machine,
            "--from-org" => &mut from,
            "--to-org" => &mut to,
            "--group" => &mut group,
            other => return Err(AdminError::Usage(format!("argument inconnu : {other}"))),
        };
        let Some(value) = rest.next() else {
            return Err(AdminError::Usage(format!("valeur attendue après {flag}")));
        };
        if slot.replace(value.as_str()).is_some() {
            return Err(AdminError::Usage(format!("{flag} donné deux fois")));
        }
    }
    let request = TransferRequest {
        machine: MachineId(uuid(required(machine, "--machine")?, "--machine")?),
        from: org(required(from, "--from-org")?, "--from-org")?,
        to: org(required(to, "--to-org")?, "--to-org")?,
        group: GroupId(uuid(required(group, "--group")?, "--group")?),
    };
    if request.from == request.to {
        return Err(AdminError::Usage(
            "--from-org et --to-org désignent la même organisation".into(),
        ));
    }
    Ok(request)
}

/// Lit les arguments de `record-backup` (ceux qui suivent le nom de la sous-commande).
pub fn parse_backup_args(args: &[String]) -> Result<BackupRecord, AdminError> {
    let (mut name, mut size, mut packages) = (None, None, None);
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let slot = match flag.as_str() {
            "--name" => &mut name,
            "--size-bytes" => &mut size,
            "--packages" => &mut packages,
            other => return Err(AdminError::Usage(format!("argument inconnu : {other}"))),
        };
        let Some(value) = rest.next() else {
            return Err(AdminError::Usage(format!("valeur attendue après {flag}")));
        };
        if slot.replace(value.as_str()).is_some() {
            return Err(AdminError::Usage(format!("{flag} donné deux fois")));
        }
    }
    let record = BackupRecord {
        name: required(name, "--name")?.to_owned(),
        size_bytes: size.map(|v| count(v, "--size-bytes")).transpose()?,
        packages: packages.map(|v| count(v, "--packages")).transpose()?,
    };
    record.validate()?;
    Ok(record)
}

fn count(value: &str, flag: &str) -> Result<u64, AdminError> {
    value
        .parse()
        .map_err(|_| AdminError::Usage(format!("{flag} : entier positif attendu")))
}

fn required<'a>(value: Option<&'a str>, flag: &str) -> Result<&'a str, AdminError> {
    value.ok_or_else(|| AdminError::Usage(format!("{flag} obligatoire")))
}

fn uuid(value: &str, flag: &str) -> Result<Uuid, AdminError> {
    Uuid::parse_str(value).map_err(|_| AdminError::Usage(format!("{flag} : UUID attendu")))
}

fn org(value: &str, flag: &str) -> Result<OrgId, AdminError> {
    OrgId::new(value).map_err(|error| AdminError::Usage(format!("{flag} : {error}")))
}

/// Change la machine d'organisation. Refusé si elle est encore active ; la machine reste
/// désactivée dans l'organisation cible.
pub async fn transfer_machine(db: &Database, request: &TransferRequest) -> Result<(), AdminError> {
    let from = OrgScope::system_for(request.from.clone(), CLI_ACTOR);
    let to = OrgScope::system_for(request.to.clone(), CLI_ACTOR);
    let machine = db.get_machine(&from, request.machine).await?;
    if machine.disabled_at.is_none() {
        return Err(AdminError::MachineEnabled(request.machine));
    }
    db.transfer_machine(&from, &to, request.machine, request.group)
        .await?;
    tracing::info!(
        machine_id = %request.machine,
        from = %request.from,
        to = %request.to,
        "machine changée d'organisation"
    );
    Ok(())
}

/// Enregistre la sauvegarde au journal de l'instance.
pub async fn record_backup(db: &Database, record: &BackupRecord) -> Result<(), AdminError> {
    db.record_backup(record, env!("CARGO_PKG_VERSION")).await?;
    tracing::info!(name = %record.name, "sauvegarde enregistrée au journal de l'instance");
    Ok(())
}

/// Mode test des purges de conservation ; rend un résumé lisible (compteurs seulement).
pub async fn purge_retention_dry_run(
    db: &Database,
    core: &ServerConfig,
) -> Result<String, AdminError> {
    let report = Conservation {
        retention_days: core.audit_retention_days,
        mode: PurgeMode::DryRun,
        store: None,
        hub: None,
    }
    .run_now(db)
    .await?;
    Ok(summary(&report))
}

/// Résumé d'un passage pour la sortie standard.
pub fn summary(report: &ConservationReport) -> String {
    let verb = if report.mode.is_dry_run() {
        "à supprimer (mode test, rien n'est supprimé)"
    } else {
        "supprimé"
    };
    let mut lines = vec![format!("purge de conservation : {verb}")];
    for (kind, count) in report.history.iter().filter(|(_, n)| **n > 0) {
        lines.push(format!("  historique  {kind:<24} {count}"));
    }
    for organization in &report.organizations {
        lines.push(format!("  organisation résiliée {organization}"));
    }
    for (table, count) in report.organization_rows.iter().filter(|(_, n)| **n > 0) {
        lines.push(format!("  organisation  {table:<24} {count}"));
    }
    if report.package_files_removed > 0 {
        lines.push(format!(
            "  fichiers de paquets retirés du dépôt : {}",
            report.package_files_removed
        ));
    }
    if report.is_empty() {
        lines.push("  rien".to_owned());
    }
    if report.errors > 0 {
        lines.push(format!(
            "  {} étape(s) en échec : voir le journal, reprises au passage suivant",
            report.errors
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_resume_ne_cite_que_des_compteurs() {
        let mut report = ConservationReport {
            mode: PurgeMode::DryRun,
            ..ConservationReport::default()
        };
        assert!(summary(&report).contains("rien"));
        report.history.insert("audit_entries", 4);
        report.organizations.push("org-x".into());
        let text = summary(&report);
        assert!(text.contains("mode test"), "{text}");
        assert!(text.contains("audit_entries"), "{text}");
        assert!(text.contains("org-x"), "{text}");
    }

    #[test]
    fn purge_retention_exige_le_mode_test() {
        assert!(parse_purge_args(&args(&["--dry-run"])).is_ok());
        assert!(parse_purge_args(&[]).is_err());
        assert!(parse_purge_args(&args(&["--dry-run", "--dry-run"])).is_err());
        assert!(parse_purge_args(&args(&["--force"])).is_err());
    }

    const MACHINE: &str = "6f1c1f9e-6a43-4c55-9a1e-0d3c1b2a4f10";
    const GROUP: &str = "0b7d2c3e-9f41-4a8b-b1c2-3d4e5f607182";

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    fn complete() -> Vec<&'static str> {
        vec![
            "--machine",
            MACHINE,
            "--from-org",
            "orgAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "--to-org",
            "orgBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
            "--group",
            GROUP,
        ]
    }

    #[test]
    fn les_arguments_complets_se_lisent_dans_n_importe_quel_ordre() {
        let request = parse_transfer_args(&args(&complete())).expect("arguments");
        assert_eq!(
            request.machine,
            MachineId(Uuid::parse_str(MACHINE).expect("uuid"))
        );
        assert_eq!(request.from.as_str(), "orgAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        assert_eq!(request.to.as_str(), "orgBBBBBBBBBBBBBBBBBBBBBBBBBBBBB");
        assert_eq!(
            request.group,
            GroupId(Uuid::parse_str(GROUP).expect("uuid"))
        );
        let mut reversed: Vec<&str> = complete().chunks(2).rev().flatten().copied().collect();
        assert_eq!(
            parse_transfer_args(&args(&reversed)).expect("ordre"),
            request
        );
        reversed.push("--force");
        assert!(matches!(
            parse_transfer_args(&args(&reversed)),
            Err(AdminError::Usage(_))
        ));
    }

    #[test]
    fn un_argument_manquant_double_ou_invalide_est_refuse() {
        let all = complete();
        for missing in (0..all.len()).step_by(2) {
            let mut partial = all.clone();
            partial.drain(missing..missing + 2);
            let error = parse_transfer_args(&args(&partial)).expect_err("manquant");
            assert!(error.to_string().contains(all[missing]), "{error}");
        }
        let mut twice = all.clone();
        twice.extend(["--group", GROUP]);
        assert!(parse_transfer_args(&args(&twice)).is_err());
        let mut dangling = all.clone();
        dangling.push("--machine");
        assert!(parse_transfer_args(&args(&dangling)).is_err());
        let mut bad_uuid = all.clone();
        bad_uuid[1] = "pas-un-uuid";
        assert!(parse_transfer_args(&args(&bad_uuid)).is_err());
        let mut same = all.clone();
        same[5] = same[3];
        let error = parse_transfer_args(&args(&same)).expect_err("même organisation");
        assert!(error.to_string().contains("même organisation"), "{error}");
    }

    #[test]
    fn les_arguments_d_une_sauvegarde_se_lisent_et_se_controlent() {
        let record = parse_backup_args(&args(&[
            "--packages",
            "12",
            "--name",
            "rmm-20261130T142058Z",
            "--size-bytes",
            "1048576",
        ]))
        .expect("arguments");
        assert_eq!(
            record,
            BackupRecord {
                name: "rmm-20261130T142058Z".into(),
                size_bytes: Some(1_048_576),
                packages: Some(12),
            }
        );
        let minimal = parse_backup_args(&args(&["--name", "rmm-x"])).expect("nom seul");
        assert_eq!((minimal.size_bytes, minimal.packages), (None, None));
        for bad in [
            &["--size-bytes", "1"][..],
            &["--name", "rmm-x", "--name", "rmm-y"],
            &["--name", "rmm-x", "--size-bytes", "-1"],
            &["--name", "rmm-x", "--packages", "beaucoup"],
            &["--name", "../rmm x"],
            &["--name", "rmm-x", "--force"],
            &["--name"],
        ] {
            assert!(
                matches!(parse_backup_args(&args(bad)), Err(AdminError::Usage(_))),
                "{bad:?}"
            );
        }
    }
}
