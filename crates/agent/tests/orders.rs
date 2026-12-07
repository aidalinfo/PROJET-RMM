//! Répartition des ordres et exécution de commandes (lot 2, mode A ; CDC annexe C.6).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

mod common;

use std::time::Duration;

use common::{AgentFiles, FakeServer, RunningAgent, ServerConn, is_connected};
use rmm_agent::exec::unix::process_is_gone;
use rmm_protocol::command::{
    CommandFinished, CommandOutput, CommandStatus, ExecContext, OutputStream, ParameterValue,
    RunCommand, ScriptParameter, Shell,
};
use rmm_protocol::eventlog::{EventLogFilter, EventLogName, EventLogQuery};
use rmm_protocol::files::{
    FileDigest, FileTransfer, FileTransferResult, FilesRequest, FilesResponse, TransferDirection,
    TransferStatus,
};
use rmm_protocol::ids::{JobId, RequestId, SessionId, TransferId};
use rmm_protocol::messages::{
    AgentErrorCode, AgentMessage, ChannelRefusal, Correlation, ServerMessage,
};
use rmm_protocol::relay::{ChannelKind, ChannelParams, RelayOpen};

/// Agent connecté au faux serveur, prêt à recevoir des ordres.
struct Bench {
    _server: FakeServer,
    _files: AgentFiles,
    agent: RunningAgent,
    conn: ServerConn,
}

impl Bench {
    async fn start(extra_config: &str) -> Self {
        let server = FakeServer::start().await;
        let files = AgentFiles::new(
            &server.url(),
            server.tls().fingerprint(),
            None,
            extra_config,
        );
        let mut agent = RunningAgent::start(files.agent());
        let (conn, _) = server.accept_session(30).await;
        agent.wait_for(is_connected).await;
        Self {
            _server: server,
            _files: files,
            agent,
            conn,
        }
    }

    async fn stop(self) {
        self.agent.stop().await;
    }
}

fn order(shell: Shell, script: &str, timeout_secs: u32) -> RunCommand {
    RunCommand {
        job_id: JobId::new_random(),
        shell,
        context: ExecContext::System,
        script: script.to_owned(),
        timeout_secs,
        max_output_bytes: 1 << 20,
        parameters: Vec::new(),
    }
}

/// Lit les sorties d'une exécution jusqu'à sa fin ; vérifie la numérotation sans trou.
async fn collect(conn: &mut ServerConn, job_id: JobId) -> (Vec<CommandOutput>, CommandFinished) {
    let mut outputs = Vec::new();
    loop {
        match conn.recv().await {
            AgentMessage::CommandOutput(output) if output.job_id == job_id => {
                assert_eq!(output.seq, outputs.len() as u64, "numérotation sans trou");
                outputs.push(output);
            }
            AgentMessage::CommandFinished(finished) if finished.job_id == job_id => {
                return (outputs, finished);
            }
            other => panic!("message inattendu : {other:?}"),
        }
    }
}

fn text(outputs: &[CommandOutput], stream: OutputStream) -> String {
    outputs
        .iter()
        .filter(|output| output.stream == stream)
        .map(|output| output.data.as_str())
        .collect()
}

#[tokio::test]
async fn un_ordre_inconnu_rend_une_erreur_sans_couper_la_connexion() {
    let mut bench = Bench::start("").await;

    bench
        .conn
        .send_text(r#"{"v":1,"msg":{"type":"ordre_de_demain","x":1}}"#.to_owned())
        .await;
    match bench.conn.recv().await {
        AgentMessage::Error { correlation, error } => {
            assert_eq!(correlation, Correlation::None);
            assert_eq!(error.code, AgentErrorCode::Unsupported);
        }
        other => panic!("erreur attendue : {other:?}"),
    }

    // Un ordre connu mais mal formé : erreur, la connexion reste ouverte.
    bench
        .conn
        .send_text(r#"{"v":1,"msg":{"type":"run_command","job_id":"pas-un-uuid"}}"#.to_owned())
        .await;
    match bench.conn.recv().await {
        AgentMessage::Error { error, .. } => assert_eq!(error.code, AgentErrorCode::InvalidRequest),
        other => panic!("erreur attendue : {other:?}"),
    }

    // Un ordre connu mais non pris en charge par la plateforme Linux : erreur corrélée.
    let request_id = RequestId::new_random();
    bench
        .conn
        .send(&ServerMessage::EventLogQuery {
            request_id,
            query: EventLogQuery {
                log: EventLogName::System,
                filter: EventLogFilter::default(),
                page_size: 50,
                cursor: None,
            },
        })
        .await;
    assert_eq!(
        bench.conn.recv().await,
        AgentMessage::Error {
            correlation: Correlation::Request(request_id),
            error: rmm_protocol::messages::AgentError {
                code: AgentErrorCode::Unsupported,
                message: "journaux d'événements : non pris en charge par cet agent".into(),
            },
        }
    );

    // Un canal que la plateforme n'ouvre pas par `OpenChannel` (les fichiers passent par
    // `FileTransfer`) est refusé par le message dédié. (Le bureau distant est pris en charge sous
    // Linux : ses refus sont testés dans `crates/agent/src/linux.rs`.)
    let session_id = SessionId::new_random();
    bench
        .conn
        .send(&ServerMessage::OpenChannel {
            relay: RelayOpen {
                session_id,
                kind: ChannelKind::Files,
                url: "wss://127.0.0.1:1/relay".into(),
                token: "jeton-du-relais".into(),
            },
            params: ChannelParams::Files,
        })
        .await;
    assert_eq!(
        bench.conn.recv().await,
        AgentMessage::ChannelRefused {
            session_id,
            reason: ChannelRefusal::Unsupported,
        }
    );

    // La connexion est toujours vivante.
    bench.conn.send(&ServerMessage::Ping { seq: 9 }).await;
    assert_eq!(bench.conn.recv().await, AgentMessage::Pong { seq: 9 });
    bench.stop().await;
}

#[tokio::test]
async fn les_fichiers_passent_par_le_canal_de_controle() {
    let mut bench = Bench::start("").await;
    let guard = tempfile::tempdir().expect("répertoire temporaire");
    let dir = std::fs::canonicalize(guard.path()).expect("canonique");
    std::fs::write(dir.join("a.txt"), b"abc").expect("fichier");
    let dir_text = dir.to_str().expect("UTF-8").to_owned();

    let request_id = RequestId::new_random();
    bench
        .conn
        .send(&ServerMessage::FilesRequest {
            request_id,
            context: ExecContext::System,
            request: FilesRequest::List {
                path: Some(dir_text.clone()),
            },
        })
        .await;
    match bench.conn.recv().await {
        AgentMessage::FilesResponse {
            request_id: id,
            response: FilesResponse::Listing(listing),
        } => {
            assert_eq!(id, request_id);
            assert_eq!(listing.path.as_deref(), Some(dir_text.as_str()));
            assert_eq!(listing.entries.len(), 1);
            assert_eq!(listing.entries[0].name, "a.txt");
            assert_eq!(listing.entries[0].size, Some(3));
        }
        other => panic!("liste attendue : {other:?}"),
    }

    // Transfert dont le relais est injoignable : le résultat le dit, rien n'est créé.
    let transfer_id = TransferId::new_random();
    let session_id = SessionId::new_random();
    let target = format!("{dir_text}/b.txt");
    bench
        .conn
        .send(&ServerMessage::StartFileTransfer(FileTransfer {
            transfer_id,
            direction: TransferDirection::ToAgent,
            remote_path: target.clone(),
            expected: Some(FileDigest {
                size: 3,
                sha256: [0; 32],
            }),
            resume_from: 0,
            overwrite: false,
            context: ExecContext::System,
            relay: RelayOpen {
                session_id,
                kind: ChannelKind::Files,
                url: "wss://127.0.0.1:1/relay".into(),
                token: "jeton-du-relais".into(),
            },
            operator_name: "tech@exemple.fr".into(),
        }))
        .await;
    assert_eq!(
        bench.conn.recv().await,
        AgentMessage::FileTransferResult(FileTransferResult {
            transfer_id,
            session_id: Some(session_id),
            status: TransferStatus::Interrupted { received: 0 },
        })
    );
    assert!(!std::path::Path::new(&target).exists());
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .expect("liste")
        .map(|entry| entry.expect("entrée").file_name())
        .collect();
    assert_eq!(
        leftovers.len(),
        1,
        "aucun temporaire vide ne reste : {leftovers:?}"
    );
    bench.stop().await;
}

#[tokio::test]
async fn l_inventaire_repond_a_la_demande() {
    let mut bench = Bench::start("").await;
    let request_id = RequestId::new_random();
    bench
        .conn
        .send(&ServerMessage::InventoryRequest { request_id })
        .await;
    match bench.conn.recv().await {
        AgentMessage::Inventory {
            request_id: Some(id),
            inventory,
        } => {
            assert_eq!(id, request_id);
            assert!(!inventory.hostname.is_empty());
            assert!(!inventory.network.is_empty());
        }
        other => panic!("inventaire attendu : {other:?}"),
    }
    bench.stop().await;
}

#[tokio::test]
async fn une_commande_sh_rend_sa_sortie_son_code_et_sa_duree() {
    let mut bench = Bench::start("").await;
    let run = order(
        Shell::Sh,
        "echo bonjour\necho erreur >&2\nprintf 'é\\n'\nexit 3\n",
        30,
    );
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;
    let (outputs, finished) = collect(&mut bench.conn, job_id).await;

    assert_eq!(text(&outputs, OutputStream::Stdout), "bonjour\né\n");
    assert_eq!(text(&outputs, OutputStream::Stderr), "erreur\n");
    assert_eq!(finished.status, CommandStatus::Completed { exit_code: 3 });
    assert_eq!(finished.context, ExecContext::System);
    assert!(!finished.output_truncated);
    assert!(finished.duration_ms < 30_000);
    bench.stop().await;
}

#[tokio::test]
async fn une_commande_bash_s_execute_aussi() {
    let mut bench = Bench::start("").await;
    let run = order(Shell::Bash, "echo \"${BASH_VERSION:+bash}\"", 30);
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;
    let (outputs, finished) = collect(&mut bench.conn, job_id).await;
    assert_eq!(text(&outputs, OutputStream::Stdout), "bash\n");
    assert_eq!(finished.status, CommandStatus::Completed { exit_code: 0 });
    bench.stop().await;
}

fn parameter(name: &str, value: &str) -> ScriptParameter {
    ScriptParameter {
        name: name.to_owned(),
        value: ParameterValue::new(value),
    }
}

#[tokio::test]
async fn les_parametres_sont_lus_en_variables_d_environnement() {
    let mut bench = Bench::start("").await;
    let mut run = order(Shell::Bash, "echo \"$# $DRY_RUN $RESEAU\"", 30);
    run.parameters = vec![parameter("DRY_RUN", "1"), parameter("RESEAU", "Bureau 2")];
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;
    let (outputs, finished) = collect(&mut bench.conn, job_id).await;
    assert_eq!(text(&outputs, OutputStream::Stdout), "0 1 Bureau 2\n");
    assert_eq!(finished.status, CommandStatus::Completed { exit_code: 0 });
    bench.stop().await;
}

#[tokio::test]
async fn un_parametre_au_nom_reserve_est_refuse_sans_executer() {
    let mut bench = Bench::start("").await;
    let mut run = order(Shell::Sh, "echo ne doit pas tourner", 30);
    run.parameters = vec![parameter("LD_PRELOAD", "/tmp/x.so")];
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;
    match bench.conn.recv().await {
        AgentMessage::Error { correlation, error } => {
            assert_eq!(correlation, Correlation::Job(job_id));
            assert_eq!(error.code, AgentErrorCode::InvalidRequest);
            assert!(error.message.contains("LD_PRELOAD"), "{}", error.message);
        }
        other => panic!("erreur attendue : {other:?}"),
    }
    bench.stop().await;
}

#[tokio::test]
async fn le_delai_depasse_termine_le_processus_et_ses_enfants() {
    let mut bench = Bench::start("").await;
    // Le script lance un enfant de longue durée, publie son PID et l'attend.
    let run = order(Shell::Sh, "sleep 300 &\necho $!\nwait\n", 1);
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;
    let (outputs, finished) = collect(&mut bench.conn, job_id).await;

    assert_eq!(finished.status, CommandStatus::TimedOut);
    assert!(finished.duration_ms >= 1_000, "{}", finished.duration_ms);
    let child: u32 = text(&outputs, OutputStream::Stdout)
        .trim()
        .parse()
        .expect("PID de l'enfant");
    wait_until_gone(child).await;
    bench.stop().await;
}

#[tokio::test]
async fn l_annulation_termine_l_execution() {
    let mut bench = Bench::start("").await;
    let run = order(Shell::Sh, "sleep 300 &\necho $!\nwait\n", 300);
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;

    // Attend que le script ait démarré (PID publié), puis annule.
    let child: u32 = match bench.conn.recv().await {
        AgentMessage::CommandOutput(output) => output.data.trim().parse().expect("PID"),
        other => panic!("sortie attendue : {other:?}"),
    };
    assert!(
        !process_is_gone(child),
        "l'enfant doit tourner avant l'annulation"
    );
    bench
        .conn
        .send(&ServerMessage::CancelCommand { job_id })
        .await;
    let (_, finished) = collect(&mut bench.conn, job_id).await;
    assert_eq!(finished.status, CommandStatus::Cancelled);
    wait_until_gone(child).await;

    // Annuler une exécution qui n'existe plus est une erreur corrélée, pas une coupure.
    bench
        .conn
        .send(&ServerMessage::CancelCommand { job_id })
        .await;
    match bench.conn.recv().await {
        AgentMessage::Error { correlation, error } => {
            assert_eq!(correlation, Correlation::Job(job_id));
            assert_eq!(error.code, AgentErrorCode::NotFound);
        }
        other => panic!("erreur attendue : {other:?}"),
    }
    bench.stop().await;
}

/// Un descendant passé par `setsid` (hors du groupe et de la session du script) est terminé par
/// l'annulation comme par le délai (#14).
#[tokio::test]
async fn un_descendant_qui_change_de_session_est_termine_aussi() {
    let script = "setsid sh -c 'echo $$; exec sleep 300' &\nsleep 300\n";
    let mut bench = Bench::start("").await;

    // Délai dépassé.
    let run = order(Shell::Sh, script, 2);
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;
    let (outputs, finished) = collect(&mut bench.conn, job_id).await;
    assert_eq!(finished.status, CommandStatus::TimedOut);
    let detached: u32 = text(&outputs, OutputStream::Stdout)
        .trim()
        .parse()
        .expect("PID du descendant");
    wait_until_gone(detached).await;

    // Annulation.
    let run = order(Shell::Sh, script, 300);
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;
    let detached: u32 = match bench.conn.recv().await {
        AgentMessage::CommandOutput(output) => output.data.trim().parse().expect("PID"),
        other => panic!("sortie attendue : {other:?}"),
    };
    assert!(
        !process_is_gone(detached),
        "le descendant doit tourner avant l'annulation"
    );
    bench
        .conn
        .send(&ServerMessage::CancelCommand { job_id })
        .await;
    let (_, finished) = collect(&mut bench.conn, job_id).await;
    assert_eq!(finished.status, CommandStatus::Cancelled);
    wait_until_gone(detached).await;
    bench.stop().await;
}

#[tokio::test]
async fn la_sortie_est_plafonnee_par_l_agent() {
    // Plafond de l'agent plus bas que celui demandé par le serveur.
    let mut bench = Bench::start("[command]\nmax_output_bytes = 1000\n").await;
    let run = order(Shell::Sh, "head -c 100000 /dev/zero | tr '\\0' a\n", 30);
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;
    let (outputs, finished) = collect(&mut bench.conn, job_id).await;
    let total: usize = outputs.iter().map(|output| output.data.len()).sum();
    assert_eq!(total, 1000);
    assert!(finished.output_truncated);
    assert_eq!(finished.status, CommandStatus::Completed { exit_code: 0 });
    bench.stop().await;
}

#[tokio::test]
async fn plusieurs_executions_ne_bloquent_pas_la_boucle() {
    let mut bench = Bench::start("").await;
    let long = order(Shell::Sh, "sleep 300", 300);
    let long_id = long.job_id;
    bench.conn.send(&ServerMessage::RunCommand(long)).await;
    let short = order(Shell::Sh, "echo vite", 30);
    let short_id = short.job_id;
    bench.conn.send(&ServerMessage::RunCommand(short)).await;
    let (outputs, finished) = collect(&mut bench.conn, short_id).await;
    assert_eq!(text(&outputs, OutputStream::Stdout), "vite\n");
    assert_eq!(finished.status, CommandStatus::Completed { exit_code: 0 });

    // Le même identifiant ne peut pas être lancé deux fois.
    let mut duplicate = order(Shell::Sh, "true", 30);
    duplicate.job_id = long_id;
    bench.conn.send(&ServerMessage::RunCommand(duplicate)).await;
    match bench.conn.recv().await {
        AgentMessage::Error { correlation, error } => {
            assert_eq!(correlation, Correlation::Job(long_id));
            assert_eq!(error.code, AgentErrorCode::Busy);
        }
        other => panic!("erreur attendue : {other:?}"),
    }
    bench
        .conn
        .send(&ServerMessage::CancelCommand { job_id: long_id })
        .await;
    let (_, finished) = collect(&mut bench.conn, long_id).await;
    assert_eq!(finished.status, CommandStatus::Cancelled);
    bench.stop().await;
}

#[tokio::test]
async fn powershell_est_refuse_sous_linux_avec_la_bonne_correlation() {
    let mut bench = Bench::start("").await;
    let run = order(Shell::PowerShell, "Get-Date", 30);
    let job_id = run.job_id;
    bench.conn.send(&ServerMessage::RunCommand(run)).await;
    match bench.conn.recv().await {
        AgentMessage::Error { correlation, error } => {
            assert_eq!(correlation, Correlation::Job(job_id));
            assert_eq!(error.code, AgentErrorCode::Unsupported);
        }
        other => panic!("erreur attendue : {other:?}"),
    }
    bench.stop().await;
}

/// Sonde `/proc/<pid>` à intervalle court : après `SIGKILL`, l'enfant orphelin est récolté par
/// `init` (ou reste zombie un instant).
async fn wait_until_gone(pid: u32) {
    for _ in 0..100 {
        if process_is_gone(pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("le processus {pid} tourne encore");
}
