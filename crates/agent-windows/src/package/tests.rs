//! Déroulé complet d'une installation contre un faux système et un faux serveur.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use rmm_protocol::ids::DeploymentId;

use super::download::tests::{FakeTransport, Reply, artifact};
use super::*;

type Behaviour = Box<dyn Fn(&Path, &CommandLine, &mut dyn FnMut(&[u8])) -> ProcessEnd>;

/// Faux système : répertoires sous un dossier temporaire, processus simulés.
struct FakeSystem {
    root: tempfile::TempDir,
    winget: Option<winget::WingetInstall>,
    behaviour: Behaviour,
    runs: RefCell<Vec<(CommandLine, Option<Vec<u16>>)>>,
}

impl FakeSystem {
    fn new(behaviour: Behaviour) -> Self {
        Self {
            root: tempfile::tempdir().expect("répertoire"),
            winget: None,
            behaviour,
            runs: RefCell::new(Vec::new()),
        }
    }

    fn dir(&self, order: &PackageInstall) -> PathBuf {
        self.root.path().join(order.deployment_id.to_string())
    }

    fn runs(&self) -> Vec<(CommandLine, Option<Vec<u16>>)> {
        self.runs.borrow().clone()
    }
}

impl System for FakeSystem {
    fn work_dir(&self, name: &str) -> Result<PathBuf, String> {
        let dir = self.root.path().join(name);
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        Ok(dir)
    }

    fn system_dir(&self) -> Result<String, String> {
        Ok(r"C:\Windows\System32".into())
    }

    fn locate_winget(&self) -> Result<winget::WingetInstall, WingetError> {
        self.winget.clone().ok_or_else(|| WingetError::Absent {
            root: r"C:\Program Files\WindowsApps".into(),
            arch: "x64",
        })
    }

    fn environment(&self) -> Vec<(String, String)> {
        vec![("Path".into(), r"C:\Windows\system32".into())]
    }

    fn run(
        &self,
        line: &CommandLine,
        environment: Option<&[u16]>,
        _deadline: Instant,
        _cancel: &CancelFlag,
        output: &mut dyn FnMut(&[u8]),
    ) -> ProcessEnd {
        self.runs
            .borrow_mut()
            .push((line.clone(), environment.map(<[u16]>::to_vec)));
        (self.behaviour)(self.root.path(), line, output)
    }
}

fn order(source: PackageSource) -> PackageInstall {
    PackageInstall {
        deployment_id: DeploymentId::new_random(),
        source,
        args: Vec::new(),
        success_exit_codes: vec![0, 3010],
        timeout_secs: 600,
        attempt: Some(3),
    }
}

fn run_order(
    order: &PackageInstall,
    system: &FakeSystem,
    transport: &mut FakeTransport,
) -> (Result<PackageResult, PackageError>, Vec<PackageStage>) {
    let mut stages = Vec::new();
    let result = install(order, system, transport, &CancelFlag::new(), &mut |stage| {
        stages.push(stage)
    });
    (result, stages)
}

const CONTENT: &[u8] = b"MSI factice : contenu du paquet";

#[test]
fn un_msi_est_telecharge_verifie_installe_puis_nettoye() {
    let system = FakeSystem::new(Box::new(|_, line, _| {
        // msiexec écrit son journal à l'endroit demandé.
        let log = line
            .command_line
            .split("/L*v \"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("journal dans la ligne");
        let text: Vec<u8> = "Product: Démo -- Installation completed successfully."
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        std::fs::write(log, [&[0xFF, 0xFE][..], &text[..]].concat()).expect("journal");
        ProcessEnd::Exited(3010)
    }));
    let order = order(PackageSource::Msi {
        artifact: artifact(CONTENT),
    });
    let mut transport = FakeTransport::new(CONTENT, vec![]);
    let (result, stages) = run_order(&order, &system, &mut transport);
    let result = result.expect("ordre recevable");

    assert_eq!(
        stages,
        vec![
            PackageStage::Downloading,
            PackageStage::Verifying,
            PackageStage::Installing
        ]
    );
    assert_eq!(
        result.status,
        InstallStatus::Succeeded {
            reboot_required: true
        }
    );
    assert_eq!(result.exit_code, Some(3010));
    assert_eq!(result.attempt, Some(3), "tentative recopiée de l'ordre");
    assert_eq!(
        result.log_tail,
        "Product: Démo -- Installation completed successfully."
    );
    assert_eq!(result.deployment_id, order.deployment_id);
    let runs = system.runs();
    assert_eq!(runs.len(), 1);
    let (line, environment) = &runs[0];
    assert_eq!(line.application, r"C:\Windows\System32\msiexec.exe");
    assert!(
        line.command_line
            .contains("package.msi\" /qn /norestart /L*v")
    );
    assert!(environment.is_none());
    assert!(
        !system.dir(&order).exists(),
        "répertoire de travail supprimé"
    );
}

#[test]
fn un_paquet_altere_n_est_jamais_execute() {
    let system = FakeSystem::new(Box::new(|_, _, _| panic!("rien ne doit être lancé")));
    let order = order(PackageSource::Exe {
        artifact: artifact(CONTENT),
    });
    let mut altered = CONTENT.to_vec();
    altered[0] ^= 0xFF;
    let mut transport = FakeTransport::new(&altered, vec![]);
    let (result, stages) = run_order(&order, &system, &mut transport);
    let result = result.expect("ordre recevable");
    assert_eq!(result.status, InstallStatus::IntegrityError);
    assert!(result.log_tail.contains("SHA-256"), "{}", result.log_tail);
    assert_eq!(
        stages,
        vec![PackageStage::Downloading, PackageStage::Verifying]
    );
    assert!(system.runs().is_empty());
    assert!(!system.dir(&order).exists());
}

#[test]
fn un_exe_en_echec_rend_son_code_et_sa_sortie() {
    let system = FakeSystem::new(Box::new(|_, _, output| {
        output(b"Extraction...\r\nErreur : composant manquant\r\n");
        ProcessEnd::Exited(1603)
    }));
    let mut order = order(PackageSource::Exe {
        artifact: artifact(CONTENT),
    });
    order.args = vec!["/S".into(), "/D=C:\\Program Files\\App".into()];
    let mut transport = FakeTransport::new(CONTENT, vec![]);
    let (result, _) = run_order(&order, &system, &mut transport);
    let result = result.expect("ordre recevable");
    assert_eq!(result.exit_code, Some(1603));
    match &result.status {
        InstallStatus::Failed { reason } => assert!(reason.contains("1603"), "{reason}"),
        other => panic!("échec attendu : {other:?}"),
    }
    assert_eq!(
        result.log_tail,
        "Extraction...\nErreur : composant manquant"
    );
    let (line, _) = &system.runs()[0];
    assert!(line.application.ends_with("package.exe"));
    assert!(
        line.command_line
            .ends_with(" /S \"/D=C:\\Program Files\\App\""),
        "{}",
        line.command_line
    );
}

#[test]
fn un_telechargement_interrompu_garde_son_fichier_partiel_pour_la_reprise() {
    let system = FakeSystem::new(Box::new(|_, _, _| ProcessEnd::Exited(0)));
    let mut order = order(PackageSource::Msi {
        artifact: artifact(CONTENT),
    });
    // Le serveur envoie 5 octets puis ne répond plus : le délai de l'ordre échoit pendant le
    // téléchargement. Le blocage dure ce délai à compter de la demande, donc l'échéance est passée
    // à la coupure, quelle que soit la vitesse de la machine (un délai d'une seconde couvrant aussi
    // l'écriture et le `sync_all` du partiel dépassait parfois sur un runner chargé).
    order.timeout_secs = 1;
    let stall = Duration::from_secs(u64::from(order.timeout_secs));
    let replies = vec![Reply::Stall { limit: 5, stall }];
    let mut transport = FakeTransport::new(CONTENT, replies);
    let (result, stages) = run_order(&order, &system, &mut transport);
    let result = result.expect("ordre recevable");
    assert_eq!(result.status, InstallStatus::TimedOut);
    assert_eq!(stages, vec![PackageStage::Downloading]);
    assert_eq!(transport.offsets, vec![0]);
    let partial = system.dir(&order).join("package.msi");
    assert_eq!(
        std::fs::read(partial).expect("partiel gardé"),
        &CONTENT[..5]
    );
    assert!(system.runs().is_empty());

    // Le même ordre, relancé, reprend à l'octet 5 au lieu de tout retélécharger.
    order.timeout_secs = 600;
    let mut transport = FakeTransport::new(CONTENT, vec![]);
    let (result, stages) = run_order(&order, &system, &mut transport);
    let result = result.expect("ordre recevable");
    assert_eq!(transport.offsets, vec![5]);
    assert_eq!(
        stages,
        vec![
            PackageStage::Downloading,
            PackageStage::Verifying,
            PackageStage::Installing
        ]
    );
    assert_eq!(
        result.status,
        InstallStatus::Succeeded {
            reboot_required: false
        }
    );
    assert_eq!(system.runs().len(), 1);
}

#[test]
fn winget_absent_est_une_erreur_explicite() {
    let system = FakeSystem::new(Box::new(|_, _, _| panic!("rien ne doit être lancé")));
    let order = order(PackageSource::Winget {
        id: "7zip.7zip".into(),
        version: None,
        source: None,
    });
    let mut transport = FakeTransport::new(b"", vec![]);
    let (result, stages) = run_order(&order, &system, &mut transport);
    let result = result.expect("ordre recevable");
    match &result.status {
        InstallStatus::Failed { reason } => {
            assert!(reason.starts_with("winget absent"), "{reason}");
        }
        other => panic!("échec attendu : {other:?}"),
    }
    assert_eq!(stages, vec![PackageStage::Installing]);
    assert!(
        transport.offsets.is_empty(),
        "winget ne télécharge rien du serveur"
    );
}

fn winget_install() -> winget::WingetInstall {
    winget::WingetInstall {
        executable: PathBuf::from(r"C:\WA\App\winget.exe"),
        version: "1.29.379.0".into(),
        search_path: vec![PathBuf::from(r"C:\WA\VCLibs"), PathBuf::from(r"C:\WA\App")],
        missing: vec!["Microsoft.UI.Xaml.2.x"],
    }
}

#[test]
fn winget_est_lance_avec_son_path_et_ses_options() {
    let mut system = FakeSystem::new(Box::new(|_, _, output| {
        output(b"Successfully installed\r\n");
        ProcessEnd::Exited(0)
    }));
    system.winget = Some(winget_install());
    let order = order(PackageSource::Winget {
        id: "7zip.7zip".into(),
        version: Some("24.09".into()),
        source: None,
    });
    let mut transport = FakeTransport::new(b"", vec![]);
    let (result, _) = run_order(&order, &system, &mut transport);
    let result = result.expect("ordre recevable");
    assert_eq!(
        result.status,
        InstallStatus::Succeeded {
            reboot_required: false
        }
    );
    assert_eq!(result.log_tail, "Successfully installed");
    let (line, environment) = &system.runs()[0];
    assert_eq!(line.application, r"C:\WA\App\winget.exe");
    assert!(
        line.command_line
            .contains(" --id 7zip.7zip --exact --source winget --scope machine ")
    );
    assert!(line.command_line.ends_with(" --version 24.09"));
    assert!(
        line.command_line.contains(" --source winget "),
        "source winget par défaut (défaut X1) : {}",
        line.command_line
    );
    let environment =
        String::from_utf16(environment.as_deref().expect("environnement")).expect("utf-16");
    assert!(
        environment.starts_with(r"Path=C:\WA\VCLibs;C:\WA\App;C:\Windows\system32"),
        "{environment}"
    );
}

#[test]
fn winget_sans_ses_dll_donne_une_raison_lisible() {
    let mut system = FakeSystem::new(Box::new(|_, _, _| ProcessEnd::Exited(0xC000_0135)));
    system.winget = Some(winget_install());
    let order = order(PackageSource::Winget {
        id: "7zip.7zip".into(),
        version: None,
        source: None,
    });
    let mut transport = FakeTransport::new(b"", vec![]);
    let (result, _) = run_order(&order, &system, &mut transport);
    let result = result.expect("ordre recevable");
    assert_eq!(result.exit_code, Some(-1_073_741_515));
    match &result.status {
        InstallStatus::Failed { reason } => {
            assert!(reason.contains("0xC0000135"), "{reason}");
            assert!(reason.contains("Microsoft.UI.Xaml.2.x"), "{reason}");
        }
        other => panic!("échec attendu : {other:?}"),
    }
}

#[test]
fn un_delai_depasse_est_rendu_comme_tel() {
    let system = FakeSystem::new(Box::new(|_, _, _| ProcessEnd::TimedOut));
    let order = order(PackageSource::Exe {
        artifact: artifact(CONTENT),
    });
    let mut transport = FakeTransport::new(CONTENT, vec![]);
    let (result, _) = run_order(&order, &system, &mut transport);
    assert_eq!(result.expect("recevable").status, InstallStatus::TimedOut);
}

#[test]
fn un_ordre_irrecevable_est_refuse_avant_tout_effet() {
    let system = FakeSystem::new(Box::new(|_, _, _| panic!("rien ne doit être lancé")));
    let mut transport = FakeTransport::new(CONTENT, vec![]);

    let deb = order(PackageSource::Deb {
        artifact: artifact(CONTENT),
    });
    let (result, stages) = run_order(&deb, &system, &mut transport);
    let error = result.expect_err("deb refusé");
    assert_eq!(error.code(), AgentErrorCode::Unsupported);
    assert!(stages.is_empty());

    let mut zero = order(PackageSource::Msi {
        artifact: artifact(CONTENT),
    });
    zero.timeout_secs = 0;
    let (result, _) = run_order(&zero, &system, &mut transport);
    assert_eq!(result.expect_err("délai nul"), PackageError::ZeroTimeout);

    let injected = order(PackageSource::Winget {
        id: "7zip.7zip --source x".into(),
        version: None,
        source: None,
    });
    let (result, _) = run_order(&injected, &system, &mut transport);
    assert_eq!(
        result.expect_err("identifiant refusé").code(),
        AgentErrorCode::InvalidRequest
    );
    let injected_source = order(PackageSource::Winget {
        id: "7zip.7zip".into(),
        version: None,
        source: Some("msstore --force".into()),
    });
    let (result, _) = run_order(&injected_source, &system, &mut transport);
    assert_eq!(
        result.expect_err("source refusée").code(),
        AgentErrorCode::InvalidRequest
    );
    assert!(transport.offsets.is_empty());
    assert!(system.runs().is_empty());
}

#[test]
fn les_codes_de_retour_sont_interpretes_selon_l_ordre() {
    let defaults = [0, 3010];
    assert_eq!(
        interpret_exit(0, &defaults),
        InstallStatus::Succeeded {
            reboot_required: false
        }
    );
    assert_eq!(
        interpret_exit(3010, &defaults),
        InstallStatus::Succeeded {
            reboot_required: true
        }
    );
    assert!(matches!(
        interpret_exit(1618, &defaults),
        InstallStatus::Failed { reason } if reason.contains("déjà en cours")
    ));
    // Codes de succès propres au paquet (ex. « déjà installé » d'un installeur).
    assert_eq!(
        interpret_exit(-1_978_335_135, &[0, -1_978_335_135]),
        InstallStatus::Succeeded {
            reboot_required: false
        }
    );
    assert!(matches!(
        interpret_exit(3010, &[0]),
        InstallStatus::Failed { .. }
    ));
    assert!(matches!(
        interpret_exit(0, &[]),
        InstallStatus::Succeeded { .. }
    ));
    assert!(matches!(
        interpret_exit(1, &[]),
        InstallStatus::Failed { .. }
    ));
    assert_eq!(
        exit_reason(-1_978_335_135),
        "code de retour -1978335135 (0x8A150061)"
    );
    assert_eq!(work_dir_name("../a b\\c"), "abc");
    assert_eq!(work_dir_name(".."), "deploiement");
}

/// #339 : annulation pendant l'installation. Le résultat dit ce qui a été arrêté : un EXE et ses
/// enfants ; pour un MSI, le service Windows Installer échappe à l'objet de travail.
#[test]
fn une_installation_annulee_dit_ce_qui_a_ete_arrete() {
    for (source, detail) in [
        (
            PackageSource::Exe {
                artifact: artifact(CONTENT),
            },
            CANCELLED_INSTALLER,
        ),
        (
            PackageSource::Msi {
                artifact: artifact(CONTENT),
            },
            CANCELLED_SYSTEM_SERVICE,
        ),
    ] {
        let system = FakeSystem::new(Box::new(|_, _, _| ProcessEnd::Cancelled));
        let order = order(source);
        let mut transport = FakeTransport::new(CONTENT, vec![]);
        let (result, _) = run_order(&order, &system, &mut transport);
        let result = result.expect("ordre recevable");
        assert_eq!(
            result.status,
            InstallStatus::Cancelled {
                detail: detail.into()
            }
        );
        assert_eq!(result.attempt, Some(3));
        assert!(
            !system.dir(&order).exists(),
            "répertoire de travail nettoyé"
        );
    }
}

#[test]
fn une_installation_annulee_avant_son_lancement_n_execute_rien() {
    let system = FakeSystem::new(Box::new(|_, _, _| ProcessEnd::Exited(0)));
    let order = order(PackageSource::Exe {
        artifact: artifact(CONTENT),
    });
    let mut transport = FakeTransport::new(CONTENT, vec![]);
    let cancel = CancelFlag::new();
    cancel.cancel();
    let result =
        install(&order, &system, &mut transport, &cancel, &mut |_| {}).expect("ordre recevable");
    assert_eq!(
        result.status,
        InstallStatus::Cancelled {
            detail: CANCELLED_BEFORE_LAUNCH.into()
        }
    );
    assert!(system.runs().is_empty());
}

/// #339 : au démarrage, seuls les répertoires des déploiements interrompus disparaissent.
#[test]
fn les_restes_d_un_deploiement_interrompu_sont_supprimes() {
    let data = tempfile::tempdir().expect("répertoire");
    let packages = data.path().join(WORK_DIR);
    let (lost, other) = (DeploymentId::new_random(), DeploymentId::new_random());
    for id in [lost, other] {
        let dir = packages.join(id.to_string());
        std::fs::create_dir_all(&dir).expect("création");
        std::fs::write(dir.join("package.exe"), b"MZ").expect("écriture");
    }
    // Sans répertoire : ignoré.
    discard_work_dirs(data.path(), &[DeploymentId::new_random(), lost]);
    assert!(!packages.join(lost.to_string()).exists());
    assert!(
        packages
            .join(other.to_string())
            .join("package.exe")
            .exists()
    );
}

/// Les liens symboliques tiennent lieu de jonctions : le type de fichier les rapporte de même.
#[cfg(unix)]
#[test]
fn la_suppression_des_restes_ne_suit_aucun_lien() {
    use std::os::unix::fs::symlink;
    let id = DeploymentId::new_random();
    let outside = tempfile::tempdir().expect("répertoire");
    let target = outside.path().join(id.to_string());
    std::fs::create_dir_all(&target).expect("création");
    let kept = target.join("a-garder");
    std::fs::write(&kept, b"1").expect("écriture");

    // `packages` est un lien.
    let data = tempfile::tempdir().expect("répertoire");
    symlink(outside.path(), data.path().join(WORK_DIR)).expect("lien");
    discard_work_dirs(data.path(), &[id]);
    assert!(kept.exists());

    // Le répertoire du déploiement est un lien.
    let data = tempfile::tempdir().expect("répertoire");
    let packages = data.path().join(WORK_DIR);
    std::fs::create_dir_all(&packages).expect("création");
    symlink(&target, packages.join(id.to_string())).expect("lien");
    discard_work_dirs(data.path(), &[id]);
    assert!(kept.exists());

    // Un lien à l'intérieur du répertoire est retiré sans être suivi.
    std::fs::remove_file(packages.join(id.to_string())).expect("retrait");
    let dir = packages.join(id.to_string());
    std::fs::create_dir_all(&dir).expect("création");
    symlink(&target, dir.join("lien")).expect("lien");
    discard_work_dirs(data.path(), &[id]);
    assert!(!dir.exists());
    assert!(kept.exists());
}

#[cfg(unix)]
#[test]
fn un_reste_impossible_a_supprimer_n_arrete_pas_le_nettoyage() {
    use std::os::unix::fs::PermissionsExt;
    let data = tempfile::tempdir().expect("répertoire");
    let packages = data.path().join(WORK_DIR);
    let (stuck, next) = (DeploymentId::new_random(), DeploymentId::new_random());
    let locked = packages.join(stuck.to_string()).join("verrou");
    std::fs::create_dir_all(&locked).expect("création");
    std::fs::write(locked.join("f"), b"1").expect("écriture");
    std::fs::create_dir_all(packages.join(next.to_string())).expect("création");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).expect("droits");
    discard_work_dirs(data.path(), &[stuck, next]);
    assert!(!packages.join(next.to_string()).exists());
    // Droits rendus pour que le répertoire temporaire s'efface.
    if locked.exists() {
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("droits");
    }
}
