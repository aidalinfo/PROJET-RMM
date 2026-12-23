//! Paquets `.deb`/`.rpm` sur l'agent Linux (lot 9, fonctions du lot 5) : téléchargement épinglé
//! contre un faux serveur HTTPS (avec une coupure et une reprise), vérification de la taille et de
//! l'empreinte, puis un faux `apt-get`/`dnf` (les tests ne tournent pas en root).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use common::{FakeServer, STEP};
use rmm_agent::Outbox;
use rmm_agent::download::Downloader;
use rmm_agent::linux::LinuxPlatform;
use rmm_agent::tls::PinnedConnector;
use rmm_agent_linux::package::PackageKind;
use rmm_protocol::ids::DeploymentId;
use rmm_protocol::messages::{AgentMessage, PackageStage};
use rmm_protocol::package::{
    Artifact, CANCELLED_BEFORE_LAUNCH, InstallStatus, PackageInstall, PackageSource,
};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::server::TlsStream;
use tokio_util::sync::CancellationToken;

const PACKAGE: &[u8] = b"!<arch>\ndebian-binary   faux paquet debian pour l'essai de l'agent";

async fn read_request(tls: &mut TlsStream<TcpStream>) -> String {
    let mut request = Vec::new();
    let mut buffer = [0u8; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        let read = tokio::time::timeout(STEP, tls.read(&mut buffer))
            .await
            .expect("requête attendue")
            .expect("lecture de la requête");
        assert!(read > 0, "connexion fermée avant la fin de la requête");
        request.extend_from_slice(&buffer[..read]);
    }
    String::from_utf8(request).expect("ASCII").to_lowercase()
}

/// Écrit un script exécutable. C'est un `sh` à part qui l'écrit, jamais ce processus : un voisin
/// qui lance un programme au même moment donnerait à son enfant, entre `fork` et `exec`, une copie
/// du descripteur ouvert en écriture, et le lancement du script échouerait (`ETXTBSY`,
/// « Text file busy »). Renommer ou fermer le fichier plus tôt n'y change rien.
fn write_script(path: &Path, script: &str) {
    let status = Command::new("/bin/sh")
        .args(["-c", "printf '%s' \"$2\" > \"$1\"", "sh"])
        .arg(path)
        .arg(script)
        .status()
        .expect("lancement de sh");
    assert!(status.success(), "écriture du script : {status}");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("droits");
}

/// Faux installeur : copie le paquet reçu (dernier argument) et ses arguments dans `dir`.
fn fake_installer(dir: &Path) -> PathBuf {
    let path = dir.join("faux-apt-get");
    let script = format!(
        "#!/bin/sh\nfor last in \"$@\"; do :; done\ncp \"$last\" {out}/recu\necho \"$*\" > \
         {out}/arguments\necho \"Setting up rmm-test (1.0)\"\nexit 0\n",
        out = dir.display()
    );
    write_script(&path, &script);
    path
}

fn platform(server: &FakeServer, dir: &Path) -> LinuxPlatform {
    let connector = PinnedConnector::new(server.tls().fingerprint(), STEP).expect("connecteur");
    let downloader =
        Downloader::new(connector, server.url()).with_read_timeout(Duration::from_secs(5));
    LinuxPlatform::new()
        .expect("plateforme")
        .with_downloader(downloader)
        .with_package_cache_dir(dir.join("cache"))
        .with_installer_program(PackageKind::Deb, fake_installer(dir))
}

fn order(sha256: [u8; 32]) -> PackageInstall {
    PackageInstall {
        deployment_id: DeploymentId::new_random(),
        source: PackageSource::Deb {
            artifact: Artifact {
                url: "/packages/d1/m1/jeton".into(),
                size: PACKAGE.len() as u64,
                sha256,
            },
        },
        args: vec!["--allow-downgrades".into()],
        success_exit_codes: vec![0],
        timeout_secs: 60,
        attempt: Some(2),
    }
}

#[tokio::test]
async fn un_paquet_coupe_puis_repris_est_verifie_puis_installe() {
    let server = FakeServer::start().await;
    let dir = tempfile::tempdir().expect("répertoire");
    let platform = platform(&server, dir.path());
    let sha256: [u8; 32] = Sha256::digest(PACKAGE).into();

    let serve = async {
        let mut tls = server.accept_tls().await.expect("TLS");
        read_request(&mut tls).await;
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            PACKAGE.len()
        );
        tls.write_all(head.as_bytes()).await.expect("écriture");
        tls.write_all(&PACKAGE[..10]).await.expect("écriture");
        tls.shutdown().await.expect("fermeture");
        drop(tls);

        let mut tls = server.accept_tls().await.expect("TLS");
        let request = read_request(&mut tls).await;
        assert!(request.contains("range: bytes=10-\r\n"), "{request}");
        let rest = &PACKAGE[10..];
        let head = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 10-{}/{}\r\nContent-Length: {}\r\n\r\n",
            PACKAGE.len() - 1,
            PACKAGE.len(),
            rest.len()
        );
        tls.write_all(head.as_bytes()).await.expect("écriture");
        tls.write_all(rest).await.expect("écriture");
        tls.flush().await.expect("vidage");
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    let ((), result) = tokio::join!(
        serve,
        platform.deploy(order(sha256), Outbox::channel().0, CancellationToken::new())
    );
    let result = result.expect("ordre recevable");

    assert_eq!(
        result.status,
        InstallStatus::Succeeded {
            reboot_required: false
        },
        "{}",
        result.log_tail
    );
    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.attempt, Some(2), "tentative recopiée de l'ordre");
    assert!(
        result.log_tail.contains("Setting up rmm-test"),
        "{}",
        result.log_tail
    );
    assert_eq!(
        std::fs::read(dir.path().join("recu")).expect("paquet reçu"),
        PACKAGE
    );
    let arguments = std::fs::read_to_string(dir.path().join("arguments")).expect("arguments");
    assert!(arguments.starts_with("install -y "), "{arguments}");
    assert!(arguments.contains("--allow-downgrades /"), "{arguments}");
    let left: Vec<_> = std::fs::read_dir(dir.path().join("cache"))
        .expect("cache")
        .collect();
    assert!(
        left.is_empty(),
        "le paquet téléchargé doit être supprimé : {left:?}"
    );
}

#[tokio::test]
async fn une_empreinte_fausse_donne_integrity_error_sans_rien_executer() {
    let server = FakeServer::start().await;
    let dir = tempfile::tempdir().expect("répertoire");
    let platform = platform(&server, dir.path());

    let serve = async {
        let mut tls = server.accept_tls().await.expect("TLS");
        read_request(&mut tls).await;
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            PACKAGE.len()
        );
        tls.write_all(head.as_bytes()).await.expect("écriture");
        tls.write_all(PACKAGE).await.expect("écriture");
        tls.flush().await.expect("vidage");
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    let ((), result) = tokio::join!(
        serve,
        platform.deploy(
            order([0u8; 32]),
            Outbox::channel().0,
            CancellationToken::new()
        )
    );
    let result = result.expect("ordre recevable");
    assert_eq!(result.status, InstallStatus::IntegrityError);
    assert_eq!(result.exit_code, None);
    assert!(
        !dir.path().join("arguments").exists(),
        "l'installeur ne doit pas avoir été lancé"
    );
    let left: Vec<_> = std::fs::read_dir(dir.path().join("cache"))
        .expect("cache")
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test]
async fn un_paquet_windows_est_refuse_comme_non_pris_en_charge() {
    let server = FakeServer::start().await;
    let dir = tempfile::tempdir().expect("répertoire");
    let platform = platform(&server, dir.path());
    let mut msi = order([0u8; 32]);
    msi.source = PackageSource::Winget {
        id: "7zip.7zip".into(),
        version: None,
        source: None,
    };
    let error = platform
        .deploy(msi, Outbox::channel().0, CancellationToken::new())
        .await
        .expect_err("refus");
    assert_eq!(
        error.code,
        rmm_protocol::messages::AgentErrorCode::Unsupported
    );
    let without_downloader = LinuxPlatform::new().expect("plateforme");
    assert!(
        without_downloader
            .deploy(
                order([0u8; 32]),
                Outbox::channel().0,
                CancellationToken::new()
            )
            .await
            .is_err()
    );
}

/// #339 : annulation pendant le téléchargement, rien n'est lancé et le fichier partiel est retiré.
#[tokio::test]
async fn une_annulation_pendant_le_telechargement_n_execute_rien() {
    let server = FakeServer::start().await;
    let dir = tempfile::tempdir().expect("répertoire");
    let platform = platform(&server, dir.path());
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();

    let serve = async {
        let mut tls = server.accept_tls().await.expect("TLS");
        read_request(&mut tls).await;
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            PACKAGE.len()
        );
        tls.write_all(head.as_bytes()).await.expect("écriture");
        tls.write_all(&PACKAGE[..10]).await.expect("écriture");
        tls.flush().await.expect("vidage");
        tokio::time::sleep(Duration::from_millis(200)).await;
        trigger.cancel();
        tls
    };
    let (_tls, result) = tokio::join!(
        serve,
        platform.deploy(order([0u8; 32]), Outbox::channel().0, cancel)
    );
    assert_eq!(
        result.expect("ordre recevable").status,
        InstallStatus::Cancelled {
            detail: CANCELLED_BEFORE_LAUNCH.into()
        }
    );
    assert!(!dir.path().join("arguments").exists());
    let left: Vec<_> = std::fs::read_dir(dir.path().join("cache"))
        .expect("cache")
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// #339 : annulation une fois l'installeur lancé. Comme dpkg sous apt, l'écriture tourne dans une
/// autre session, hors du groupe de l'installeur : rien n'est interrompu, l'agent dit que c'est trop
/// tard et rend la vraie issue.
#[tokio::test]
async fn une_annulation_apres_le_lancement_laisse_finir_l_ecriture() {
    let server = FakeServer::start().await;
    let dir = tempfile::tempdir().expect("répertoire");
    let writing = dir.path().join("installeur-qui-ecrit");
    write_script(
        &writing,
        &format!(
            "#!/bin/sh\nsetsid sh -c 'touch {out}/debut; while [ ! -e {out}/suite ]; do sleep 0.05; done; touch {out}/fin' &\nwait $!\n",
            out = dir.path().display()
        ),
    );
    let platform = platform(&server, dir.path()).with_installer_program(PackageKind::Deb, writing);
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let (outbox, mut messages) = Outbox::channel();
    let order = order(Sha256::digest(PACKAGE).into());
    let deployment_id = order.deployment_id;

    let serve = async {
        let mut tls = server.accept_tls().await.expect("TLS");
        read_request(&mut tls).await;
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            PACKAGE.len()
        );
        tls.write_all(head.as_bytes()).await.expect("écriture");
        tls.write_all(PACKAGE).await.expect("écriture");
        tls.flush().await.expect("vidage");
        tokio::time::timeout(STEP, async {
            while !dir.path().join("debut").exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("installeur lancé");
        trigger.cancel();
        let answer = tokio::time::timeout(STEP, messages.recv())
            .await
            .expect("réponse à l'annulation");
        assert_eq!(
            answer,
            Some(AgentMessage::PackageProgress {
                deployment_id,
                stage: PackageStage::StopTooLate,
            })
        );
        assert!(!dir.path().join("fin").exists(), "l'écriture est en cours");
        std::fs::write(dir.path().join("suite"), b"").expect("écriture");
    };
    let ((), result) = tokio::join!(serve, platform.deploy(order, outbox, cancel));
    assert_eq!(
        result.expect("ordre recevable").status,
        InstallStatus::Succeeded {
            reboot_required: false
        }
    );
    assert!(
        dir.path().join("fin").exists(),
        "l'écriture est allée au bout"
    );
}
