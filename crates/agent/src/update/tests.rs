//! Machine à états de la mise à jour, sur un vrai système de fichiers temporaire, avec un faux
//! candidat (processus scripté) et l'horloge figée de tokio. Les téléchargements contre un faux
//! serveur sont dans `tests/update.rs`.

#![cfg(unix)]

use std::path::Path;

use rmm_protocol::package::Artifact;

use super::guard::{self, GuardEnd, GuardService, ServiceImage};
use super::ops::tests::PowerCut;
use super::probation::tests::{FakeLauncher, Script};
use super::switch::UnixSwitch;
use super::*;
use crate::tls::PinnedConnector;

const OLD: &str = "0.2.0";
const NEW: &str = "0.3.0";

/// Contenu d'un « binaire » de test : sa version.
fn binary(version: &str) -> Vec<u8> {
    format!("#!binaire {version}").into_bytes()
}

/// Version du binaire présent à `path` (ce que le gestionnaire de services démarrerait).
fn version_at(path: &Path) -> String {
    let bytes = std::fs::read(path).expect("le chemin de démarrage désigne toujours un binaire");
    if bytes == binary(OLD) {
        OLD.into()
    } else if bytes == binary(NEW) {
        NEW.into()
    } else {
        panic!("binaire de démarrage inattendu : {bytes:?}")
    }
}

struct Machine {
    dir: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("répertoire");
        std::fs::create_dir(dir.path().join("bin")).expect("bin");
        std::fs::create_dir(dir.path().join("etat")).expect("état");
        std::fs::write(dir.path().join("bin/rmm-agent"), binary(OLD)).expect("binaire");
        Self { dir }
    }

    fn boot(&self) -> std::path::PathBuf {
        self.dir.path().join("bin/rmm-agent")
    }

    fn state_dir(&self) -> std::path::PathBuf {
        self.dir.path().join("etat")
    }

    fn updater(&self, version: &str, script: Script, ops: Arc<dyn FsOps>) -> Updater {
        let connector =
            PinnedConnector::new([0u8; 32], Duration::from_secs(1)).expect("connecteur");
        Updater::new(UpdaterConfig {
            state_dir: self.state_dir(),
            downloader: Downloader::new(connector, "wss://127.0.0.1:9/agent"),
            switch: Arc::new(UnixSwitch::new(self.boot(), Arc::clone(&ops))),
            launcher: Arc::new(FakeLauncher::new(script)),
            child_args: vec![OsString::from("run")],
            current_version: version.into(),
            ops,
            signature: SignaturePolicy::Disabled,
        })
    }

    /// Ce que `prepare` laisse après un téléchargement vérifié : candidat et journal `Staged`.
    fn stage(&self, updater: &Updater) -> Result<Prepared, JournalError> {
        let staged = self.boot().with_file_name("rmm-agent.new");
        std::fs::write(&staged, binary(NEW)).expect("candidat");
        updater.journal().save(&Journal::Staged {
            version: NEW.into(),
            from_version: OLD.into(),
            staged: staged.clone(),
        })?;
        Ok(Prepared {
            version: NEW.into(),
            staged,
            rollback_after: Duration::from_secs(60),
        })
    }

    /// Fichiers du répertoire du binaire, triés.
    fn bin_files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.dir.path().join("bin"))
            .expect("liste")
            .map(|entry| {
                entry
                    .expect("entrée")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }
}

fn connects() -> Script {
    Script {
        connects_after: Some((Duration::from_secs(2), NEW.into())),
        ..Script::default()
    }
}

fn order(version: &str, size: u64) -> AgentUpdate {
    AgentUpdate {
        version: version.into(),
        artifact: Artifact {
            url: "/packages/agent/x".into(),
            size,
            sha256: [0u8; 32],
        },
        signature: None,
        rollback_after_secs: 120,
    }
}

fn is_rolled_back(update: &UpdateStatus) -> bool {
    update.version == NEW
        && matches!(&update.state, UpdateState::RolledBack { failed_version, reason: Some(_) } if failed_version == NEW)
}

#[test]
fn une_version_est_un_identifiant_sur() {
    for good in ["0.3.0", "1.0.0-rc.1", "1.0.0+build.5", "2026_11"] {
        assert!(validate_version(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "../0.3.0",
        ".hidden",
        "0.3.0/x",
        "0.3 0",
        "0.3.0\\x",
        &"9".repeat(65),
    ] {
        assert!(validate_version(bad).is_err(), "{bad}");
    }
}

#[test]
fn le_delai_de_retour_arriere_est_borne() {
    assert_eq!(clamp_rollback_after(0), MIN_ROLLBACK_AFTER);
    assert_eq!(clamp_rollback_after(120), Duration::from_secs(120));
    assert_eq!(clamp_rollback_after(u32::MAX), MAX_ROLLBACK_AFTER);
}

#[tokio::test]
async fn les_ordres_irrecevables_sont_refuses_avant_tout_telechargement() {
    let machine = Machine::new();
    let updater = machine.updater(OLD, Script::default(), Arc::new(RealFs));
    let (outbox, mut rx) = Outbox::channel();

    let same = updater.prepare(order(OLD, 10), &outbox).await;
    assert!(
        matches!(&same, Err(PrepareError::Rejected(reason)) if reason.contains("déjà installée")),
        "{same:?}"
    );
    let invalid = updater.prepare(order("../x", 10), &outbox).await;
    assert!(
        matches!(invalid, Err(PrepareError::Rejected(_))),
        "{invalid:?}"
    );
    let empty = updater.prepare(order(NEW, 0), &outbox).await;
    assert!(matches!(empty, Err(PrepareError::Rejected(_))), "{empty:?}");
    let huge = updater
        .prepare(order(NEW, MAX_BINARY_SIZE + 1), &outbox)
        .await;
    assert!(matches!(huge, Err(PrepareError::Rejected(_))), "{huge:?}");

    // Une mise à jour déjà journalisée : occupée.
    machine.stage(&updater).expect("journal");
    let busy = updater.prepare(order(NEW, 10), &outbox).await;
    assert_eq!(busy, Err(PrepareError::Busy));

    assert!(rx.try_recv().is_err(), "aucun « Downloading » envoyé");
    assert_eq!(version_at(&machine.boot()), OLD);
}

#[tokio::test(start_paused = true)]
async fn un_essai_reussi_bascule_et_le_nouvel_agent_confirme() {
    let machine = Machine::new();
    let old = machine.updater(OLD, connects(), Arc::new(RealFs));
    let prepared = machine.stage(&old).expect("préparation");

    let end = old.probation(prepared, &CancellationToken::new()).await;
    assert_eq!(end, ProbationEnd::Committed);
    assert_eq!(version_at(&machine.boot()), NEW);
    assert_eq!(machine.bin_files(), ["rmm-agent", "rmm-agent.previous"]);
    assert!(matches!(
        old.journal().load().expect("journal"),
        Some(Journal::Committed { boots: 0, .. })
    ));

    // Redémarrage sur le nouveau binaire.
    let new = machine.updater(NEW, Script::default(), Arc::new(RealFs));
    let Reconciled::AwaitConfirm { record, within } = new.reconcile() else {
        panic!("le nouvel agent doit attendre sa confirmation");
    };
    assert_eq!(within, Duration::from_secs(60));
    new.confirm(&record);
    assert_eq!(machine.bin_files(), ["rmm-agent"]);
    assert_eq!(new.journal().load().expect("journal"), None);
    assert_eq!(new.reconcile(), Reconciled::Nothing);
}

#[tokio::test(start_paused = true)]
async fn un_essai_rate_laisse_l_ancien_binaire_intact() {
    for script in [
        Script::default(),
        Script {
            exits_after: Some(Duration::from_secs(1)),
            ..Script::default()
        },
    ] {
        let machine = Machine::new();
        let old = machine.updater(OLD, script, Arc::new(RealFs));
        let prepared = machine.stage(&old).expect("préparation");
        let end = old.probation(prepared, &CancellationToken::new()).await;
        let ProbationEnd::Failed(update) = end else {
            panic!("échec attendu : {end:?}");
        };
        assert!(is_rolled_back(&update), "{update:?}");
        assert_eq!(version_at(&machine.boot()), OLD);
        assert_eq!(machine.bin_files(), ["rmm-agent"]);
        assert_eq!(old.journal().load().expect("journal"), None);
    }
}

#[tokio::test(start_paused = true)]
async fn un_essai_interrompu_est_conclu_au_demarrage_suivant() {
    let machine = Machine::new();
    let old = machine.updater(OLD, Script::default(), Arc::new(RealFs));
    let prepared = machine.stage(&old).expect("préparation");
    let shutdown = CancellationToken::new();
    shutdown.cancel();
    assert_eq!(
        old.probation(prepared, &shutdown).await,
        ProbationEnd::Interrupted
    );
    assert!(matches!(
        old.journal().load().expect("journal"),
        Some(Journal::Staged { .. })
    ));

    let restarted = machine.updater(OLD, Script::default(), Arc::new(RealFs));
    let Reconciled::Report(update) = restarted.reconcile() else {
        panic!("le retour arrière doit être rapporté");
    };
    assert!(is_rolled_back(&update), "{update:?}");
    assert_eq!(machine.bin_files(), ["rmm-agent"]);
    assert_eq!(version_at(&machine.boot()), OLD);
}

#[tokio::test(start_paused = true)]
async fn un_nouvel_agent_qui_ne_se_connecte_pas_apres_la_bascule_remet_l_ancien() {
    let machine = Machine::new();
    let old = machine.updater(OLD, connects(), Arc::new(RealFs));
    let prepared = machine.stage(&old).expect("préparation");
    assert_eq!(
        old.probation(prepared, &CancellationToken::new()).await,
        ProbationEnd::Committed
    );

    let new = machine.updater(NEW, Script::default(), Arc::new(RealFs));
    let Reconciled::AwaitConfirm { record, .. } = new.reconcile() else {
        panic!("attente de confirmation");
    };
    // Délai dépassé sans poignée de main.
    assert_eq!(new.restore_now(&record), Reconciled::RestartNow);
    assert_eq!(version_at(&machine.boot()), OLD);

    // L'ancien agent redémarre et rapporte le retour arrière.
    let back = machine.updater(OLD, Script::default(), Arc::new(RealFs));
    let Reconciled::Report(update) = back.reconcile() else {
        panic!("le retour arrière doit être rapporté");
    };
    assert!(is_rolled_back(&update), "{update:?}");
    assert_eq!(machine.bin_files(), ["rmm-agent"]);
    assert_eq!(back.journal().load().expect("journal"), None);
}

#[tokio::test(start_paused = true)]
async fn un_nouvel_agent_qui_boucle_en_plantage_est_remplace_par_l_ancien() {
    let machine = Machine::new();
    let old = machine.updater(OLD, connects(), Arc::new(RealFs));
    let prepared = machine.stage(&old).expect("préparation");
    assert_eq!(
        old.probation(prepared, &CancellationToken::new()).await,
        ProbationEnd::Committed
    );
    for _ in 0..MAX_BOOTS {
        let new = machine.updater(NEW, Script::default(), Arc::new(RealFs));
        assert!(matches!(new.reconcile(), Reconciled::AwaitConfirm { .. }));
        // … et le processus plante avant sa poignée de main.
    }
    let new = machine.updater(NEW, Script::default(), Arc::new(RealFs));
    assert_eq!(new.reconcile(), Reconciled::RestartNow);
    assert_eq!(version_at(&machine.boot()), OLD);
}

/// Coupure de courant après chaque opération de fichier possible, de l'écriture du journal
/// `Staged` jusqu'à la fin de la bascule. Après chaque coupure, la machine redémarre sur ce que
/// désigne le chemin de démarrage : celui-ci désigne toujours un binaire complet, et le démarrage
/// conclut proprement (ancien : retour arrière rapporté, rien ne reste ; nouveau : confirmation).
#[tokio::test(start_paused = true)]
async fn une_coupure_de_courant_a_chaque_etape_reste_recuperable() {
    let mut cut_somewhere = false;
    for budget in 0..12 {
        let machine = Machine::new();
        let power = Arc::new(PowerCut::after(budget));
        let old = machine.updater(OLD, connects(), Arc::clone(&power) as Arc<dyn FsOps>);
        let end = match machine.stage(&old) {
            Ok(prepared) => Some(old.probation(prepared, &CancellationToken::new()).await),
            Err(_) => None,
        };
        let tripped = power.tripped() && end != Some(ProbationEnd::Committed);
        cut_somewhere |= tripped;

        // Redémarrage sur le binaire désigné par le chemin de démarrage.
        let me = version_at(&machine.boot());
        let booted = machine.updater(&me, Script::default(), Arc::new(RealFs));
        match booted.reconcile() {
            Reconciled::AwaitConfirm { record, .. } => {
                assert_eq!(me, NEW, "budget {budget}");
                booted.confirm(&record);
            }
            Reconciled::Report(update) => {
                assert_eq!(me, OLD, "budget {budget}");
                assert!(is_rolled_back(&update), "budget {budget} : {update:?}");
            }
            Reconciled::Nothing => assert_eq!(me, OLD, "budget {budget}"),
            Reconciled::RestartNow => panic!("budget {budget} : redémarrage inattendu"),
        }
        assert_eq!(machine.bin_files(), ["rmm-agent"], "budget {budget}");
        assert_eq!(
            booted.journal().load().expect("journal"),
            None,
            "budget {budget}"
        );
        if !tripped {
            assert_eq!(
                me, NEW,
                "sans coupure, la mise à jour aboutit (budget {budget})"
            );
        }
    }
    assert!(
        cut_somewhere,
        "au moins une coupure doit avoir eu lieu en cours de route"
    );
}

/// Un journal altéré (c'est un fichier du répertoire d'état) ne doit désigner aucun autre fichier :
/// il est traité comme illisible. La préparation échoue au lieu de se croire occupée, et le
/// démarrage l'efface sans rien supprimer, renommer ni démarrer d'après lui.
#[tokio::test]
async fn un_journal_aux_chemins_alteres_est_traite_comme_illisible() {
    let machine = Machine::new();
    let boot = machine.boot();
    let victim = machine.dir.path().join("precieux");
    let committed = |record: CommitRecord| Journal::Committed {
        version: NEW.into(),
        from_version: OLD.into(),
        record,
        rollback_after_secs: 60,
        boots: 0,
    };
    let tampered = [
        Journal::Staged {
            version: NEW.into(),
            from_version: OLD.into(),
            staged: victim.clone(),
        },
        Journal::Staged {
            version: "../x".into(),
            from_version: OLD.into(),
            staged: boot.with_file_name("rmm-agent.new"),
        },
        committed(CommitRecord {
            current: boot.clone(),
            previous: victim.clone(),
            previous_sha256: None,
        }),
        committed(CommitRecord {
            current: victim.clone(),
            previous: boot.with_file_name("rmm-agent.previous"),
            previous_sha256: None,
        }),
    ];
    for journal in tampered {
        // Lu par l'ancien agent comme par le nouveau.
        for version in [OLD, NEW] {
            std::fs::write(&victim, b"precieux").expect("victime");
            let updater = machine.updater(version, Script::default(), Arc::new(RealFs));
            updater.journal().save(&journal).expect("journal");
            assert!(
                matches!(
                    updater
                        .journal()
                        .load_checked(updater.config.switch.as_ref()),
                    Err(JournalError::Inconsistent { .. })
                ),
                "{journal:?}"
            );
            if version == OLD {
                let (outbox, _rx) = Outbox::channel();
                let prepared = updater.prepare(order(NEW, 10), &outbox).await;
                assert!(
                    matches!(prepared, Err(PrepareError::Failed(_))),
                    "{journal:?} : {prepared:?}"
                );
            }
            assert_eq!(updater.reconcile(), Reconciled::Nothing, "{journal:?}");
            assert_eq!(updater.journal().load().expect("journal"), None);
            assert_eq!(std::fs::read(&victim).expect("victime"), b"precieux");
            assert_eq!(version_at(&boot), OLD);
            assert_eq!(machine.bin_files(), ["rmm-agent"]);
        }
    }
}

/// Service principal simulé pour le gardien : le binaire désigné est celui du chemin de démarrage.
struct FakeService {
    boot: std::path::PathBuf,
    restarts: std::sync::Mutex<u32>,
    ensured: std::sync::Mutex<u32>,
}

impl FakeService {
    fn new(machine: &Machine) -> Self {
        Self {
            boot: machine.boot(),
            restarts: std::sync::Mutex::new(0),
            ensured: std::sync::Mutex::new(0),
        }
    }

    fn restarts(&self) -> u32 {
        *self.restarts.lock().expect("verrou")
    }

    fn ensured(&self) -> u32 {
        *self.ensured.lock().expect("verrou")
    }
}

impl GuardService for FakeService {
    fn classify(&self, _record: &CommitRecord) -> std::io::Result<ServiceImage> {
        Ok(if version_at(&self.boot) == NEW {
            ServiceImage::Current
        } else {
            ServiceImage::Previous
        })
    }

    fn restart(&self, _record: &CommitRecord) -> std::io::Result<()> {
        *self.restarts.lock().expect("verrou") += 1;
        Ok(())
    }

    fn ensure_running(&self) -> std::io::Result<()> {
        *self.ensured.lock().expect("verrou") += 1;
        Ok(())
    }
}

/// Bascule faite par l'ancien agent après un essai réussi (délai de la campagne : 60 s).
async fn committed_machine() -> Machine {
    let machine = Machine::new();
    let old = machine.updater(OLD, connects(), Arc::new(RealFs));
    let prepared = machine.stage(&old).expect("préparation");
    assert_eq!(
        old.probation(prepared, &CancellationToken::new()).await,
        ProbationEnd::Committed
    );
    assert_eq!(version_at(&machine.boot()), NEW);
    machine
}

/// Le gardien tel que le lance le service `rmm-agent-recovery` : journal du répertoire d'état et
/// bascule du système.
async fn run_guard(
    machine: &Machine,
    service: &FakeService,
    shutdown: &CancellationToken,
) -> GuardEnd {
    let ops: Arc<dyn FsOps> = Arc::new(RealFs);
    let store = JournalStore::new(&machine.state_dir(), Arc::clone(&ops));
    let switch = UnixSwitch::new(machine.boot(), ops);
    guard::watch(&store, &switch, service, shutdown).await
}

/// Le nouveau binaire n'atteint jamais notre code (plantage avant `StartServiceCtrlDispatcher`,
/// ou appel jamais fait) : le compteur `boots` n'avance pas. Le gardien remet l'ancien binaire au
/// délai, relance le service, et l'ancien agent rapporte le retour arrière.
#[tokio::test(start_paused = true)]
async fn le_gardien_remet_l_ancien_binaire_quand_le_nouveau_ne_demarre_jamais() {
    let machine = committed_machine().await;
    let service = FakeService::new(&machine);
    let started = tokio::time::Instant::now();
    let end = run_guard(&machine, &service, &CancellationToken::new()).await;
    assert_eq!(end, GuardEnd::Restored);
    let limit = guard::deadline(Duration::from_secs(60));
    let elapsed = started.elapsed();
    assert!(
        elapsed >= limit && elapsed < limit + guard::POLL,
        "{elapsed:?}"
    );
    assert_eq!(version_at(&machine.boot()), OLD);
    assert_eq!(service.restarts(), 1);

    let back = machine.updater(OLD, Script::default(), Arc::new(RealFs));
    let Reconciled::Report(update) = back.reconcile() else {
        panic!("le retour arrière doit être rapporté par l'ancien agent");
    };
    assert!(is_rolled_back(&update), "{update:?}");
    assert_eq!(machine.bin_files(), ["rmm-agent"]);
    assert_eq!(back.journal().load().expect("journal"), None);

    // Idempotent : relancé, le gardien ne trouve plus rien à faire.
    let again = run_guard(&machine, &service, &CancellationToken::new()).await;
    assert_eq!(again, GuardEnd::NothingToDo);
    assert_eq!(service.restarts(), 1);
}

/// Le nouveau binaire atteint `reconcile` puis plante, en boucle : la règle `MAX_BOOTS` du nouvel
/// agent s'applique, le gardien ne la devance pas et constate seulement le retour.
#[tokio::test(start_paused = true)]
async fn le_gardien_laisse_max_boots_conclure_une_boucle_de_plantages() {
    let machine = committed_machine().await;
    let service = FakeService::new(&machine);
    let shutdown = CancellationToken::new();
    let reboots = async {
        for _ in 0..MAX_BOOTS {
            let new = machine.updater(NEW, Script::default(), Arc::new(RealFs));
            assert!(matches!(new.reconcile(), Reconciled::AwaitConfirm { .. }));
            // Plantage, relance par le SCM : l'écart reste sous le délai du gardien.
            tokio::time::sleep(guard::deadline(Duration::from_secs(60)) - Duration::from_secs(30))
                .await;
        }
        let new = machine.updater(NEW, Script::default(), Arc::new(RealFs));
        assert_eq!(new.reconcile(), Reconciled::RestartNow);
    };
    let (end, ()) = tokio::join!(run_guard(&machine, &service, &shutdown), reboots);
    assert_eq!(end, GuardEnd::AlreadyRestored);
    assert_eq!(
        service.restarts(),
        0,
        "le gardien n'a rien restauré lui-même"
    );
    assert_eq!(service.ensured(), 1);
    assert_eq!(version_at(&machine.boot()), OLD);
}

/// Un nouvel agent vivant qui ne se connecte pas se remet en arrière à son propre délai, avant
/// celui du gardien.
#[tokio::test(start_paused = true)]
async fn le_delai_interne_du_nouvel_agent_passe_avant_le_gardien() {
    let machine = committed_machine().await;
    let service = FakeService::new(&machine);
    let alive = async {
        let new = machine.updater(NEW, Script::default(), Arc::new(RealFs));
        let Reconciled::AwaitConfirm { record, within } = new.reconcile() else {
            panic!("attente de confirmation");
        };
        tokio::time::sleep(within).await;
        assert_eq!(new.restore_now(&record), Reconciled::RestartNow);
    };
    let never = CancellationToken::new();
    let (end, ()) = tokio::join!(run_guard(&machine, &service, &never), alive);
    assert_eq!(end, GuardEnd::AlreadyRestored);
    assert_eq!(service.restarts(), 0);
}

/// Le nouvel agent confirme : le gardien s'arrête sans rien toucher.
#[tokio::test(start_paused = true)]
async fn le_gardien_s_efface_quand_le_nouvel_agent_confirme() {
    let machine = committed_machine().await;
    let service = FakeService::new(&machine);
    let confirms = async {
        let new = machine.updater(NEW, Script::default(), Arc::new(RealFs));
        let Reconciled::AwaitConfirm { record, .. } = new.reconcile() else {
            panic!("attente de confirmation");
        };
        tokio::time::sleep(Duration::from_secs(10)).await;
        new.confirm(&record);
    };
    let never = CancellationToken::new();
    let (end, ()) = tokio::join!(run_guard(&machine, &service, &never), confirms);
    assert_eq!(end, GuardEnd::NothingToDo);
    assert_eq!(version_at(&machine.boot()), NEW);
    assert_eq!(service.restarts() + service.ensured(), 0);
}

/// Arrêt de la machine pendant la surveillance : le gardien reprend à zéro au démarrage suivant
/// (aucun état sur disque) et conclut.
#[tokio::test(start_paused = true)]
async fn le_gardien_interrompu_reprend_au_demarrage_suivant() {
    let machine = committed_machine().await;
    let service = FakeService::new(&machine);
    let shutdown = CancellationToken::new();
    let token = shutdown.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(100)).await;
        token.cancel();
    });
    assert_eq!(
        run_guard(&machine, &service, &shutdown).await,
        GuardEnd::Interrupted
    );
    assert_eq!(version_at(&machine.boot()), NEW);
    assert_eq!(
        run_guard(&machine, &service, &CancellationToken::new()).await,
        GuardEnd::Restored
    );
    assert_eq!(version_at(&machine.boot()), OLD);
}

/// Un journal altéré ne fait rien restaurer.
#[tokio::test(start_paused = true)]
async fn le_gardien_ne_suit_pas_un_journal_altere() {
    let machine = committed_machine().await;
    let service = FakeService::new(&machine);
    let store = JournalStore::new(&machine.state_dir(), Arc::new(RealFs));
    store
        .save(&Journal::Committed {
            version: NEW.into(),
            from_version: OLD.into(),
            record: CommitRecord {
                current: machine.boot(),
                previous: machine.dir.path().join("precieux"),
                previous_sha256: None,
            },
            rollback_after_secs: 60,
            boots: 0,
        })
        .expect("journal");
    let end = run_guard(&machine, &service, &CancellationToken::new()).await;
    assert!(matches!(end, GuardEnd::LeftAlone(_)), "{end:?}");
    assert_eq!(version_at(&machine.boot()), NEW);
    assert_eq!(service.restarts() + service.ensured(), 0);
}
