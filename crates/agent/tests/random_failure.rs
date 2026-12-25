//! Aléa du système indisponible : l'agent échoue sans créer de clé ni parler au serveur (dossier
//! CSPN, document 04).
//!
//! La panne est réelle du point de vue du programme : un filtre seccomp posé sur le **seul fil du
//! test** fait échouer l'appel système `getrandom` avec `EIO`. Le produit n'a aucun point d'injection.
//! `EIO` et non `EPERM` ou `ENOSYS`, que les bibliothèques prennent pour un noyau sans `getrandom` et
//! contournent par `/dev/urandom`.
//!
//! Les glibc récentes servent `getrandom` depuis le vDSO, sans appel système une fois amorcées : le
//! filtre n'y verrait rien. Chaque essai se rejoue donc dans un processus fils où glibc ne peut pas
//! réserver l'état du vDSO (`mmap` avec `MAP_DROPPABLE` refusé) et revient à l'appel système.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

mod common;

use std::collections::hash_map::RandomState;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use common::{FakeServer, STEP, random_signing_key};
use futures_util::StreamExt;
use rmm_agent::handshake::{HandshakeParams, perform};
use rmm_agent::keystore::{generate_signing_key, load_or_create_agent_key};
use rmm_agent::tls::PinnedConnector;
use rmm_agent::{ConnectError, FileKeyStore, KeyStoreError};
use rmm_protocol::handshake::{AgentInfo, Arch, OsFamily};
use tokio_tungstenite::tungstenite::Message;

/// Présente dans le processus fils, où l'essai se joue réellement.
const CHILD_MARKER: &str = "RMM_TEST_RANDOM_FAILURE_CHILD";

/// Type de projection mémoire réservé à l'état du vDSO (`linux/mman.h`), et masque du type.
const MAP_DROPPABLE: u32 = 0x08;
const MAP_TYPE: u32 = 0x0f;

/// Décalages dans `struct seccomp_data` : numéro d'appel, puis mot de poids faible du 4e argument.
const SYSCALL_NUMBER: u32 = 0;
const FOURTH_ARGUMENT: u32 = 16 + 3 * 8;

const LOAD: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
const MASK: u16 = (libc::BPF_ALU | libc::BPF_AND | libc::BPF_K) as u16;
const JUMP_IF_EQUAL: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
const RETURN: u16 = (libc::BPF_RET | libc::BPF_K) as u16;

const fn instruction(code: u16, jt: u8, jf: u8, k: u32) -> libc::sock_filter {
    libc::sock_filter { code, jt, jf, k }
}

/// Pose un filtre seccomp sur le fil courant. Sans allocation : appelable entre `fork` et `exec`.
fn install_filter(filter: &[libc::sock_filter]) -> std::io::Result<()> {
    let program = libc::sock_fprog {
        len: filter.len() as u16,
        filter: filter.as_ptr().cast_mut(),
    };
    let (on, off): (libc::c_ulong, libc::c_ulong) = (1, 0);
    // SAFETY : `program` et `filter` vivent pendant les deux appels, que le noyau copie sans les
    // modifier ; ils ne changent que les droits du fil courant.
    let installed = unsafe {
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, on, off, off, off) == 0
            && libc::prctl(
                libc::PR_SET_SECCOMP,
                libc::c_ulong::from(libc::SECCOMP_MODE_FILTER),
                &raw const program,
            ) == 0
    };
    if installed {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Joue `body` dans un processus fils où `getrandom` passe toujours par l'appel système.
fn without_vdso_random(test_name: &str, body: fn()) {
    if std::env::var_os(CHILD_MARKER).is_some() {
        body();
        return;
    }
    let filter = [
        instruction(LOAD, 0, 0, SYSCALL_NUMBER),
        instruction(JUMP_IF_EQUAL, 0, 4, libc::SYS_mmap as u32),
        instruction(LOAD, 0, 0, FOURTH_ARGUMENT),
        instruction(MASK, 0, 0, MAP_TYPE),
        instruction(JUMP_IF_EQUAL, 0, 1, MAP_DROPPABLE),
        instruction(RETURN, 0, 0, libc::SECCOMP_RET_ERRNO | libc::ENOMEM as u32),
        instruction(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW),
    ];
    let mut command = Command::new(std::env::current_exe().expect("binaire d'essai"));
    command
        .args(["--exact", test_name, "--nocapture"])
        .env(CHILD_MARKER, "1");
    // SAFETY : entre `fork` et `exec`, la fermeture n'appelle que `prctl`, sans allocation.
    unsafe {
        command.pre_exec(move || install_filter(&filter));
    }
    let output = command.output().expect("processus fils");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Fait échouer `getrandom` avec `EIO` pour le fil courant, jusqu'à sa fin.
fn break_system_random() {
    // Les graines des tables de hachage du fil sont tirées une fois : avant la panne, sinon la
    // bibliothèque standard panique à la première table créée.
    let _seeded = RandomState::new();

    install_filter(&[
        instruction(LOAD, 0, 0, SYSCALL_NUMBER),
        instruction(JUMP_IF_EQUAL, 0, 1, libc::SYS_getrandom as u32),
        instruction(RETURN, 0, 0, libc::SECCOMP_RET_ERRNO | libc::EIO as u32),
        instruction(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW),
    ])
    .expect("filtre seccomp");
    assert!(
        getrandom::fill(&mut [0u8; 32]).is_err(),
        "la panne d'aléa n'a pas pris"
    );
}

#[test]
fn sans_alea_aucune_cle_d_agent_n_est_creee() {
    without_vdso_random(
        "sans_alea_aucune_cle_d_agent_n_est_creee",
        no_key_without_random,
    );
}

fn no_key_without_random() {
    let dir = tempfile::tempdir().expect("répertoire");
    let store = FileKeyStore::new(dir.path().join("etat"));
    let key_path = store.agent_key_path();
    std::thread::spawn(move || {
        break_system_random();
        assert!(matches!(
            generate_signing_key(),
            Err(KeyStoreError::Random(_))
        ));
        assert!(matches!(
            load_or_create_agent_key(&store),
            Err(KeyStoreError::Random(_))
        ));
    })
    .join()
    .expect("fil du test");
    assert!(!key_path.exists(), "aucune clé ne doit être écrite");
}

#[test]
fn sans_alea_l_agent_n_envoie_rien_au_serveur() {
    without_vdso_random(
        "sans_alea_l_agent_n_envoie_rien_au_serveur",
        nothing_sent_without_random,
    );
}

fn nothing_sent_without_random() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("exécuteur du serveur");
    let server = Arc::new(runtime.block_on(FakeServer::start()));
    let accepting = Arc::clone(&server);
    let first_frame = runtime.spawn(async move {
        let mut conn = accepting.accept().await;
        tokio::time::timeout(STEP, conn.ws.next())
            .await
            .expect("délai")
    });

    let (url, pin) = (server.url(), server.tls().fingerprint());
    let agent_key = random_signing_key();
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("exécuteur de l'agent")
            .block_on(async move {
                let connector = PinnedConnector::new(pin, Duration::from_secs(5)).expect("TLS");
                let (mut ws, seen) = connector.connect(&url).await.expect("connexion");
                break_system_random();

                // Nonce de la poignée de main applicative.
                let params = HandshakeParams {
                    seen_certificate: seen,
                    pinned_certificate: pin,
                    agent_key: &agent_key,
                    known_server_key: None,
                    enrollment_token: Some("jeton-de-groupe-42"),
                    info: AgentInfo {
                        agent_version: "0.0.0".into(),
                        os: OsFamily::Linux,
                        arch: Arch::X86_64,
                        hostname: "PC-SANS-ALEA".into(),
                        os_version: "test".into(),
                        capabilities: Vec::new(),
                        on_probation: false,
                    },
                    timeout: Duration::from_secs(5),
                };
                let error = perform(&mut ws, params).await.expect_err("échec attendu");
                assert!(matches!(error, ConnectError::Random(_)), "{error:?}");
                drop(ws);

                // Aléa de TLS (fournisseur `ring`) : la connexion suivante n'aboutit pas non plus.
                let error = connector.connect(&url).await.expect_err("échec attendu");
                assert!(matches!(error, ConnectError::Tls(_)), "{error:?}");
            });
    })
    .join()
    .expect("fil de l'agent");

    let frame = runtime.block_on(first_frame).expect("tâche du serveur");
    assert!(
        !matches!(frame, Some(Ok(Message::Text(_)))),
        "aucune trame de poignée de main attendue : {frame:?}"
    );
}
