//! Tests portables (Linux) du transfert de fichiers : toute la logique, jambe du relais simulée.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rmm_protocol::files::{DirectoryListing, EntryKind, FileDigest};
use rmm_protocol::ids::{SessionId, TransferId};
use rmm_protocol::relay::{ChannelKind, RelayOpen};
use sha2::{Digest, Sha256};

use super::*;

const FLAVOR: PathFlavor = PathFlavor::Unix;

async fn prepare(flavor: PathFlavor, order: &FileTransfer) -> Prepared {
    super::prepare(flavor, order, open_sole).await
}

async fn run_transfer(order: FileTransfer, context: ChannelContext) -> FileTransferResult {
    super::run_transfer(order, context, open_sole).await
}

/// Jambe simulée : ce que le spectateur envoie arrive par `incoming`, ce que l'agent envoie part
/// dans `outgoing`.
struct TestLeg {
    incoming: mpsc::Receiver<RelayFrame>,
    outgoing: mpsc::UnboundedSender<RelayFrame>,
}

#[async_trait]
impl Leg for TestLeg {
    async fn send(&mut self, frame: RelayFrame) -> Result<(), LegLost> {
        self.outgoing.send(frame).map_err(|_| LegLost)
    }

    async fn recv(&mut self) -> Option<RelayFrame> {
        self.incoming.recv().await
    }

    async fn close(&mut self, _reason: &str) {}
}

/// Le spectateur.
struct Viewer {
    to_agent: Option<mpsc::Sender<RelayFrame>>,
    from_agent: mpsc::UnboundedReceiver<RelayFrame>,
}

impl Viewer {
    async fn send(&self, frame: RelayFrame) {
        self.to_agent
            .as_ref()
            .expect("jambe ouverte")
            .send(frame)
            .await
            .expect("envoi vers l'agent");
    }

    /// Coupure du spectateur.
    fn hang_up(&mut self) {
        self.to_agent = None;
    }

    async fn control(&mut self) -> FilesControl {
        match self.from_agent.recv().await.expect("trame de l'agent") {
            RelayFrame::Control(json) => {
                FilesControl::parse_from(&json, LegRole::Agent).expect("contrôle lisible")
            }
            other => panic!("contrôle attendu : {other:?}"),
        }
    }

    async fn data_until_control(&mut self) -> (Vec<u8>, FilesControl) {
        let mut data = Vec::new();
        loop {
            match self.from_agent.recv().await.expect("trame de l'agent") {
                RelayFrame::Data(bytes) => {
                    assert!(bytes.len() <= rmm_protocol::files::FILE_CHUNK_BYTES);
                    data.extend_from_slice(&bytes);
                }
                RelayFrame::Control(json) => {
                    let control =
                        FilesControl::parse_from(&json, LegRole::Agent).expect("contrôle lisible");
                    return (data, control);
                }
                RelayFrame::Close(reason) => panic!("fermeture inattendue : {reason}"),
            }
        }
    }
}

/// Lance l'échange d'un transfert préparé ; rend le spectateur et l'issue à venir.
fn start(
    prepared: Prepared,
    cancel: CancellationToken,
) -> (Viewer, tokio::task::JoinHandle<TransferStatus>) {
    start_with(prepared, cancel, CloseOrigin::default())
}

fn start_with(
    prepared: Prepared,
    cancel: CancellationToken,
    origin: CloseOrigin,
) -> (Viewer, tokio::task::JoinHandle<TransferStatus>) {
    let (to_agent, incoming) = mpsc::channel(64);
    let (outgoing, from_agent) = mpsc::unbounded_channel();
    let mut leg = TestLeg { incoming, outgoing };
    let task = tokio::spawn(async move { drive(prepared, &mut leg, &cancel, &origin).await });
    (
        Viewer {
            to_agent: Some(to_agent),
            from_agent,
        },
        task,
    )
}

fn content(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i.wrapping_mul(31) % 251) as u8).collect()
}

fn digest_of(bytes: &[u8]) -> FileDigest {
    FileDigest {
        size: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

/// Répertoire de test sous sa forme canonique.
fn workdir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("répertoire temporaire");
    let path = fs::canonicalize(dir.path()).expect("canonique");
    (dir, path)
}

fn text(path: &Path) -> String {
    path.to_str().expect("chemin UTF-8").to_owned()
}

fn order(direction: TransferDirection, path: &Path, expected: Option<FileDigest>) -> FileTransfer {
    FileTransfer {
        transfer_id: TransferId::new_random(),
        direction,
        remote_path: text(path),
        expected,
        resume_from: 0,
        overwrite: false,
        context: ExecContext::System,
        relay: RelayOpen {
            session_id: SessionId::new_random(),
            kind: ChannelKind::Files,
            url: "/relay".into(),
            token: "jeton".into(),
        },
        operator_name: String::new(),
    }
}

/// Fichiers temporaires de transfert restant dans `dir`.
fn parts(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .expect("liste")
        .map(|entry| entry.expect("entrée").path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".rmm-") && name.ends_with(".part"))
        })
        .collect()
}

async fn send_all(viewer: &Viewer, bytes: &[u8], chunk: usize) {
    for piece in bytes.chunks(chunk) {
        viewer.send(RelayFrame::Data(piece.to_vec())).await;
    }
}

fn refused(prepared: Prepared) -> FilesError {
    match prepared {
        Prepared::Refused(error) => error,
        Prepared::Upload(_) | Prepared::Download(_) => panic!("refus attendu"),
    }
}

#[tokio::test]
async fn un_envoi_complet_arrive_verifie_sans_temporaire() {
    let (_guard, dir) = workdir();
    let data = content(3 * 1024 * 1024 + 17);
    let target = dir.join("setup.msi");
    let order = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));

    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    assert_eq!(
        viewer.control().await,
        FilesControl::Ready {
            offset: 0,
            size: data.len() as u64
        }
    );
    // Pendant le transfert, rien n'est visible à l'emplacement cible.
    send_all(&viewer, &data[..1024 * 1024], 64 * 1024).await;
    assert!(!target.exists());
    send_all(&viewer, &data[1024 * 1024..], 64 * 1024).await;
    assert_eq!(
        viewer.control().await,
        FilesControl::Done {
            path: text(&target),
            digest: digest_of(&data)
        }
    );
    assert_eq!(
        task.await.expect("tâche"),
        TransferStatus::Completed {
            digest: digest_of(&data)
        }
    );
    assert_eq!(fs::read(&target).expect("cible"), data);
    assert!(parts(&dir).is_empty(), "aucun temporaire ne doit rester");
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(&target).expect("cible").permissions().mode();
    assert_eq!(mode & 0o777, 0o644);
}

#[tokio::test]
async fn un_envoi_coupe_au_milieu_reprend_au_decalage_garde() {
    let (_guard, dir) = workdir();
    let data = content(2 * 1024 * 1024 + 5);
    let half = 1024 * 1024 + 3;
    let target = dir.join("pilote.zip");
    let mut first = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));

    // Première tentative : coupure après la moitié.
    let (mut viewer, task) = start(prepare(FLAVOR, &first).await, CancellationToken::new());
    viewer.control().await;
    send_all(&viewer, &data[..half], 100_000).await;
    viewer.hang_up();
    assert_eq!(
        task.await.expect("tâche"),
        TransferStatus::Interrupted {
            received: half as u64
        }
    );
    assert!(!target.exists(), "jamais de fichier partiel à la cible");
    let kept = parts(&dir);
    assert_eq!(kept.len(), 1);
    assert_eq!(
        fs::metadata(&kept[0]).expect("temporaire").len(),
        half as u64
    );

    // Reprise : le spectateur demande plus que ce qui est gardé, l'agent annonce ce qu'il a.
    first.resume_from = data.len() as u64;
    let (mut viewer, task) = start(prepare(FLAVOR, &first).await, CancellationToken::new());
    assert_eq!(
        viewer.control().await,
        FilesControl::Ready {
            offset: half as u64,
            size: data.len() as u64
        }
    );
    send_all(&viewer, &data[half..], 100_000).await;
    assert!(matches!(viewer.control().await, FilesControl::Done { .. }));
    assert_eq!(
        task.await.expect("tâche"),
        TransferStatus::Completed {
            digest: digest_of(&data)
        }
    );
    assert_eq!(fs::read(&target).expect("cible"), data);
    assert!(parts(&dir).is_empty());
}

#[tokio::test]
async fn une_reprise_en_deca_du_garde_tronque_le_temporaire() {
    let (_guard, dir) = workdir();
    let data = content(500_000);
    let target = dir.join("a.bin");
    let mut order = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));

    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    viewer.control().await;
    send_all(&viewer, &data[..300_000], 50_000).await;
    viewer.hang_up();
    task.await.expect("tâche");

    // La destination n'a confirmé que 120 000 octets : l'agent reprend là, pas au-delà.
    order.resume_from = 120_000;
    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    assert_eq!(
        viewer.control().await,
        FilesControl::Ready {
            offset: 120_000,
            size: 500_000
        }
    );
    send_all(&viewer, &data[120_000..], 50_000).await;
    viewer.control().await;
    assert!(matches!(
        task.await.expect("tâche"),
        TransferStatus::Completed { .. }
    ));
    assert_eq!(fs::read(&target).expect("cible"), data);
}

#[tokio::test]
async fn une_empreinte_fausse_supprime_le_temporaire_et_ne_laisse_rien() {
    let (_guard, dir) = workdir();
    let data = content(700_000);
    let target = dir.join("faux.bin");
    let mut expected = digest_of(&data);
    expected.sha256[0] ^= 0xff;
    let order = order(TransferDirection::ToAgent, &target, Some(expected));

    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    viewer.control().await;
    send_all(&viewer, &data, 65_536).await;
    match viewer.control().await {
        FilesControl::Failed { error } => assert_eq!(error.code, FilesErrorCode::Integrity),
        other => panic!("échec attendu : {other:?}"),
    }
    assert_eq!(task.await.expect("tâche"), TransferStatus::IntegrityError);
    assert!(!target.exists());
    assert!(parts(&dir).is_empty());
}

#[tokio::test]
async fn un_surplus_de_donnees_est_une_faute_de_protocole() {
    let (_guard, dir) = workdir();
    let data = content(1000);
    let target = dir.join("court.bin");
    let order = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));

    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    viewer.control().await;
    viewer.send(RelayFrame::Data(content(1001))).await;
    match viewer.control().await {
        FilesControl::Failed { error } => assert_eq!(error.code, FilesErrorCode::Protocol),
        other => panic!("échec attendu : {other:?}"),
    }
    assert!(matches!(
        task.await.expect("tâche"),
        TransferStatus::Failed {
            code: Some(FilesErrorCode::Protocol),
            ..
        }
    ));
    assert!(!target.exists());
    assert!(parts(&dir).is_empty());
}

#[tokio::test]
async fn un_abandon_supprime_le_temporaire_une_annulation_le_garde() {
    let (_guard, dir) = workdir();
    let data = content(400_000);
    let target = dir.join("abandon.bin");

    let aborted = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));
    let (mut viewer, task) = start(prepare(FLAVOR, &aborted).await, CancellationToken::new());
    viewer.control().await;
    send_all(&viewer, &data[..100_000], 50_000).await;
    // Un contrôle inconnu ou usurpé est ignoré ; l'abandon, lui, arrête tout.
    viewer
        .send(RelayFrame::Control(
            br#"{"type":"ready","offset":0,"size":1}"#.to_vec(),
        ))
        .await;
    viewer.send(RelayFrame::Control(b"{".to_vec())).await;
    viewer
        .send(RelayFrame::Control(br#"{"type":"abort"}"#.to_vec()))
        .await;
    assert!(matches!(
        viewer.control().await,
        FilesControl::Failed { .. }
    ));
    assert!(matches!(
        task.await.expect("tâche"),
        TransferStatus::Failed {
            code: Some(FilesErrorCode::Cancelled),
            ..
        }
    ));
    assert!(parts(&dir).is_empty());

    let cancelled = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));
    let cancel = CancellationToken::new();
    let (mut viewer, task) = start(prepare(FLAVOR, &cancelled).await, cancel.clone());
    viewer.control().await;
    send_all(&viewer, &data[..100_000], 50_000).await;
    cancel.cancel();
    // Ce qui est annoncé gardé est exactement ce qui est sur le disque.
    let TransferStatus::Interrupted { received } = task.await.expect("tâche") else {
        panic!("interruption attendue");
    };
    assert!(received <= 100_000);
    let kept = parts(&dir);
    match kept.as_slice() {
        [] => assert_eq!(received, 0, "un temporaire vide est supprimé"),
        [part] => assert_eq!(fs::metadata(part).expect("temporaire").len(), received),
        _ => panic!("un seul temporaire attendu : {kept:?}"),
    }
    assert!(!target.exists());
}

#[tokio::test]
async fn un_fichier_vide_est_mis_en_place_aussitot() {
    let (_guard, dir) = workdir();
    let target = dir.join("vide.txt");
    let order = order(TransferDirection::ToAgent, &target, Some(digest_of(b"")));
    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    assert_eq!(
        viewer.control().await,
        FilesControl::Ready { offset: 0, size: 0 }
    );
    assert!(matches!(viewer.control().await, FilesControl::Done { .. }));
    assert!(matches!(
        task.await.expect("tâche"),
        TransferStatus::Completed { .. }
    ));
    assert_eq!(fs::read(&target).expect("cible"), b"");
}

#[tokio::test]
async fn un_fichier_existant_n_est_remplace_que_sur_demande() {
    let (_guard, dir) = workdir();
    let target = dir.join("existant.txt");
    fs::write(&target, b"ancien").expect("cible");
    let data = b"nouveau contenu".to_vec();

    let mut order = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));
    let prepared = prepare(FLAVOR, &order).await;
    let (mut viewer, task) = start(prepared, CancellationToken::new());
    match viewer.control().await {
        FilesControl::Failed { error } => assert_eq!(error.code, FilesErrorCode::AlreadyExists),
        other => panic!("refus attendu : {other:?}"),
    }
    assert!(matches!(
        task.await.expect("tâche"),
        TransferStatus::Failed {
            code: Some(FilesErrorCode::AlreadyExists),
            ..
        }
    ));
    assert_eq!(fs::read(&target).expect("cible"), b"ancien");

    order.overwrite = true;
    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    viewer.control().await;
    send_all(&viewer, &data, 4).await;
    viewer.control().await;
    assert!(matches!(
        task.await.expect("tâche"),
        TransferStatus::Completed { .. }
    ));
    assert_eq!(fs::read(&target).expect("cible"), data);
}

/// Envoie `data` sur `target` avec écrasement ; rend l'issue du transfert.
async fn overwrite(target: &Path, data: &[u8]) -> TransferStatus {
    let mut order = order(TransferDirection::ToAgent, target, Some(digest_of(data)));
    order.overwrite = true;
    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    viewer.control().await;
    send_all(&viewer, data, 4).await;
    viewer.control().await;
    task.await.expect("tâche")
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode");
}

/// Propriétaire, groupe et mode complet (bits spéciaux compris).
fn rights(path: &Path) -> (u32, u32, u32) {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::symlink_metadata(path).expect("métadonnées");
    (metadata.uid(), metadata.gid(), metadata.mode() & 0o7777)
}

#[tokio::test]
async fn un_ecrasement_conserve_le_mode_du_fichier_remplace() {
    let (_guard, dir) = workdir();
    for mode in [0o600, 0o640, 0o664, 0o755] {
        let target = dir.join(format!("mode-{mode:o}"));
        fs::write(&target, b"ancien").expect("cible");
        set_mode(&target, mode);
        let before = rights(&target);

        assert!(matches!(
            overwrite(&target, b"nouveau secret").await,
            TransferStatus::Completed { .. }
        ));
        assert_eq!(fs::read(&target).expect("cible"), b"nouveau secret");
        assert_eq!(rights(&target), before, "droits de {mode:o}");
    }
    assert!(parts(&dir).is_empty());
}

#[tokio::test]
async fn un_ecrasement_ne_reprend_ni_setuid_ni_setgid() {
    let (_guard, dir) = workdir();
    let target = dir.join("special");
    fs::write(&target, b"ancien").expect("cible");
    set_mode(&target, 0o6750);
    assert_eq!(rights(&target).2, 0o6750, "bits spéciaux posés");

    assert!(matches!(
        overwrite(&target, b"nouveau").await,
        TransferStatus::Completed { .. }
    ));
    assert_eq!(rights(&target).2, 0o750);
}

/// Sous root : un autre propriétaire et un autre groupe. Sinon, un groupe secondaire du compte, seul
/// changement permis sans privilège ; un compte sans groupe secondaire ne peut rien préparer.
#[tokio::test]
async fn un_ecrasement_conserve_proprietaire_et_groupe() {
    let (_guard, dir) = workdir();
    let target = dir.join("service.conf");
    fs::write(&target, b"ancien").expect("cible");
    let (uid, gid, _) = rights(&target);
    let (owner, group) = if uid == 0 {
        (12_345, 23_456)
    } else {
        let output = std::process::Command::new("id")
            .arg("-G")
            .output()
            .expect("id -G");
        let groups = String::from_utf8(output.stdout).expect("groupes");
        let other = groups
            .split_whitespace()
            .map(|group| group.parse::<u32>().expect("gid"))
            .find(|group| *group != gid);
        let Some(other) = other else {
            eprintln!("IGNORÉ : ni root ni groupe secondaire, propriétaire non modifiable");
            return;
        };
        (uid, other)
    };
    std::os::unix::fs::chown(&target, Some(owner), Some(group)).expect("chown");
    set_mode(&target, 0o640);

    assert!(matches!(
        overwrite(&target, b"nouveau").await,
        TransferStatus::Completed { .. }
    ));
    assert_eq!(rights(&target), (owner, group, 0o640));
}

/// Liste d'accès POSIX (forme brute du noyau) : propriétaire `rw`, compte `uid` `r`, groupe
/// propriétaire sans droit, masque `r`, autres sans droit. Le mode affiché est `0640`.
#[cfg(target_os = "linux")]
fn named_user_acl(uid: u32) -> Vec<u8> {
    const NO_ID: u32 = u32::MAX;
    let mut acl = 2u32.to_le_bytes().to_vec();
    for (tag, perm, id) in [
        (0x01u16, 6u16, NO_ID),
        (0x02, 4, uid),
        (0x04, 0, NO_ID),
        (0x10, 4, NO_ID),
        (0x20, 0, NO_ID),
    ] {
        acl.extend_from_slice(&tag.to_le_bytes());
        acl.extend_from_slice(&perm.to_le_bytes());
        acl.extend_from_slice(&id.to_le_bytes());
    }
    acl
}

/// Pose une liste d'accès ; `false` si le système de fichiers n'en a pas.
#[cfg(target_os = "linux")]
fn set_acl(path: &Path, name: &std::ffi::CStr, acl: &[u8]) -> bool {
    let path = std::ffi::CString::new(text(path)).expect("chemin");
    // SAFETY : chaînes terminées par un octet nul, tampon lisible de la longueur annoncée.
    let status = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            acl.as_ptr().cast(),
            acl.len(),
            0,
        )
    };
    if status == 0 {
        return true;
    }
    let error = std::io::Error::last_os_error();
    assert_eq!(error.raw_os_error(), Some(libc::EOPNOTSUPP), "{error}");
    eprintln!("IGNORÉ : pas de liste d'accès sur ce système de fichiers");
    false
}

#[cfg(target_os = "linux")]
fn acl_of(path: &Path) -> Option<Vec<u8>> {
    let path = std::ffi::CString::new(text(path)).expect("chemin");
    let mut value = vec![0u8; 1024];
    // SAFETY : chaînes terminées par un octet nul, tampon inscriptible de la longueur annoncée.
    let read = unsafe {
        libc::getxattr(
            path.as_ptr(),
            c"system.posix_acl_access".as_ptr(),
            value.as_mut_ptr().cast(),
            value.len(),
        )
    };
    let len = usize::try_from(read).ok()?;
    value.truncate(len);
    Some(value)
}

/// Sans la liste, le mode `0640` ouvrirait la lecture au groupe propriétaire, qui n'y avait pas droit.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn un_ecrasement_conserve_la_liste_d_acces() {
    let (_guard, dir) = workdir();
    let target = dir.join("acl.conf");
    fs::write(&target, b"ancien").expect("cible");
    let acl = named_user_acl(rights(&target).0);
    if !set_acl(&target, c"system.posix_acl_access", &acl) {
        return;
    }
    assert_eq!(rights(&target).2, 0o640);

    assert!(matches!(
        overwrite(&target, b"nouveau").await,
        TransferStatus::Completed { .. }
    ));
    assert_eq!(acl_of(&target), Some(acl));
    assert_eq!(rights(&target).2, 0o640);
}

/// Le temporaire hérite de la liste par défaut du répertoire : elle ne doit pas ouvrir un fichier qui
/// n'en avait pas.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn un_ecrasement_n_ajoute_pas_la_liste_par_defaut_du_repertoire() {
    let (_guard, dir) = workdir();
    let target = dir.join("sans-acl.conf");
    fs::write(&target, b"ancien").expect("cible");
    set_mode(&target, 0o640);
    if !set_acl(
        &dir,
        c"system.posix_acl_default",
        &named_user_acl(rights(&dir).0),
    ) {
        return;
    }

    assert!(matches!(
        overwrite(&target, b"nouveau").await,
        TransferStatus::Completed { .. }
    ));
    assert_eq!(acl_of(&target), None);
    assert_eq!(rights(&target).2, 0o640);
}

#[tokio::test]
async fn les_liens_ne_sont_ni_ecrits_ni_lus_a_travers() {
    let (_guard, dir) = workdir();
    let real = dir.join("reel");
    fs::create_dir(&real).expect("répertoire");
    let alias = dir.join("alias");
    symlink(&real, &alias).expect("lien de répertoire");
    let secret = real.join("secret.txt");
    fs::write(&secret, b"secret").expect("fichier");
    let file_link = dir.join("lien.txt");
    symlink(&secret, &file_link).expect("lien de fichier");
    let data = b"x".to_vec();

    // Écriture à travers un répertoire lien : refusée, avec le chemin canonique.
    let upload = order(
        TransferDirection::ToAgent,
        &alias.join("a.txt"),
        Some(digest_of(&data)),
    );
    let error = refused(prepare(FLAVOR, &upload).await);
    assert_eq!(error.code, FilesErrorCode::Redirected);
    assert_eq!(error.canonical, Some(text(&real)));
    assert!(!real.join("a.txt").exists());

    // Écriture sur un lien final, même avec écrasement : refusée, la cible du lien est intacte.
    let mut upload = order(
        TransferDirection::ToAgent,
        &file_link,
        Some(digest_of(&data)),
    );
    upload.overwrite = true;
    assert_eq!(
        refused(prepare(FLAVOR, &upload).await).code,
        FilesErrorCode::IsLink
    );
    assert_eq!(fs::read(&secret).expect("fichier"), b"secret");

    // Lecture d'un lien final ou à travers un répertoire lien : refusée.
    let download = order(TransferDirection::FromAgent, &file_link, None);
    assert_eq!(
        refused(prepare(FLAVOR, &download).await).code,
        FilesErrorCode::IsLink
    );
    let download = order(
        TransferDirection::FromAgent,
        &alias.join("secret.txt"),
        None,
    );
    assert_eq!(
        refused(prepare(FLAVOR, &download).await).code,
        FilesErrorCode::Redirected
    );

    // Un lien posé d'avance à la place du fichier temporaire n'est pas suivi.
    let target = dir.join("cible.txt");
    let planted = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));
    let part = dir.join(format!(".rmm-{}.part", planted.transfer_id));
    symlink(&secret, &part).expect("lien piégé");
    let (mut viewer, task) = start(prepare(FLAVOR, &planted).await, CancellationToken::new());
    viewer.control().await;
    send_all(&viewer, &data, 1).await;
    viewer.control().await;
    assert!(matches!(
        task.await.expect("tâche"),
        TransferStatus::Completed { .. }
    ));
    assert_eq!(fs::read(&secret).expect("fichier"), b"secret");
    assert_eq!(fs::read(&target).expect("cible"), data);

    // Chemins hors des règles : refusés avant tout accès.
    let relative = FileTransfer {
        remote_path: "tmp/a.txt".into(),
        ..order(TransferDirection::ToAgent, &target, Some(digest_of(&data)))
    };
    assert_eq!(
        refused(prepare(FLAVOR, &relative).await).code,
        FilesErrorCode::InvalidPath
    );
    let dotted = FileTransfer {
        remote_path: format!("{}/../a.txt", text(&real)),
        ..order(TransferDirection::ToAgent, &target, Some(digest_of(&data)))
    };
    assert_eq!(
        refused(prepare(FLAVOR, &dotted).await).code,
        FilesErrorCode::InvalidPath
    );
}

#[tokio::test]
async fn une_recuperation_reprend_au_decalage_et_donne_l_empreinte_entiere() {
    let (_guard, dir) = workdir();
    let data = content(1024 * 1024 + 99);
    let source = dir.join("journal.log");
    fs::write(&source, &data).expect("source");

    // Coupure après le premier morceau.
    let mut order = order(TransferDirection::FromAgent, &source, None);
    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    assert_eq!(
        viewer.control().await,
        FilesControl::Ready {
            offset: 0,
            size: data.len() as u64
        }
    );
    viewer.hang_up();
    assert!(matches!(
        task.await.expect("tâche"),
        TransferStatus::Interrupted { .. }
    ));

    // Reprise à un décalage : la suite, puis l'empreinte du fichier entier.
    let offset = 300_001;
    order.resume_from = offset as u64;
    let (mut viewer, task) = start(prepare(FLAVOR, &order).await, CancellationToken::new());
    assert_eq!(
        viewer.control().await,
        FilesControl::Ready {
            offset: offset as u64,
            size: data.len() as u64
        }
    );
    let (received, done) = viewer.data_until_control().await;
    assert_eq!(received, data[offset..]);
    assert_eq!(
        done,
        FilesControl::Done {
            path: text(&source),
            digest: digest_of(&data)
        }
    );
    assert_eq!(
        task.await.expect("tâche"),
        TransferStatus::Completed {
            digest: digest_of(&data)
        }
    );

    // Décalage au-delà de la fin : refusé.
    order.resume_from = data.len() as u64 + 1;
    assert_eq!(
        refused(prepare(FLAVOR, &order).await).code,
        FilesErrorCode::Changed
    );
    // Un répertoire n'est pas un fichier.
    let directory = FileTransfer {
        remote_path: text(&dir),
        resume_from: 0,
        ..order.clone()
    };
    assert_eq!(
        refused(prepare(FLAVOR, &directory).await).code,
        FilesErrorCode::NotAFile
    );
}

#[tokio::test]
async fn un_meme_transfert_ne_tourne_pas_deux_fois() {
    let (_guard, dir) = workdir();
    let data = content(10);
    let order = order(
        TransferDirection::ToAgent,
        &dir.join("a.bin"),
        Some(digest_of(&data)),
    );
    let first = prepare(FLAVOR, &order).await;
    assert!(matches!(first, Prepared::Upload(_)));
    assert_eq!(
        refused(prepare(FLAVOR, &order).await).code,
        FilesErrorCode::Busy
    );
    drop(first);
    assert!(matches!(prepare(FLAVOR, &order).await, Prepared::Upload(_)));
}

#[tokio::test]
async fn les_temporaires_abandonnes_depuis_longtemps_sont_supprimes() {
    let (_guard, dir) = workdir();
    let old = dir.join(format!(".rmm-{}.part", TransferId::new_random()));
    let recent = dir.join(format!(".rmm-{}.part", TransferId::new_random()));
    let foreign = dir.join(".autre.part");
    for path in [&old, &recent, &foreign] {
        fs::write(path, b"x").expect("fichier");
    }
    let eight_days = SystemTime::now() - Duration::from_secs(8 * 24 * 3600);
    for path in [&old, &foreign] {
        fs::File::options()
            .write(true)
            .open(path)
            .expect("ouverture")
            .set_modified(eight_days)
            .expect("date");
    }
    let data = content(10);
    let order = order(
        TransferDirection::ToAgent,
        &dir.join("a.bin"),
        Some(digest_of(&data)),
    );
    let prepared = prepare(FLAVOR, &order).await;
    assert!(matches!(prepared, Prepared::Upload(_)));
    assert!(!old.exists());
    assert!(recent.exists());
    assert!(foreign.exists(), "seuls nos temporaires sont concernés");
}

#[tokio::test]
async fn le_contexte_utilisateur_connecte_est_refuse_explicitement() {
    let (_guard, dir) = workdir();
    let mut order = order(TransferDirection::FromAgent, &dir.join("a"), None);
    order.context = ExecContext::LoggedOnUser;
    assert_eq!(
        refused(prepare(FLAVOR, &order).await).code,
        FilesErrorCode::Unsupported
    );
    let response = handle_request_as(
        FLAVOR,
        ExecContext::LoggedOnUser,
        FilesRequest::List { path: None },
    )
    .await;
    assert!(matches!(
        response,
        FilesResponse::Failed(FilesError {
            code: FilesErrorCode::Unsupported,
            ..
        })
    ));
}

async fn request(request: FilesRequest) -> FilesResponse {
    handle_request_as(FLAVOR, ExecContext::System, request).await
}

async fn listing(path: Option<&Path>) -> DirectoryListing {
    match request(FilesRequest::List {
        path: path.map(text),
    })
    .await
    {
        FilesResponse::Listing(listing) => listing,
        other => panic!("liste attendue : {other:?}"),
    }
}

fn failure(response: FilesResponse) -> FilesErrorCode {
    match response {
        FilesResponse::Failed(error) => error.code,
        other => panic!("échec attendu : {other:?}"),
    }
}

#[tokio::test]
async fn la_liste_d_un_repertoire_classe_et_decrit_ses_entrees() {
    let (_guard, dir) = workdir();
    fs::write(dir.join("b.txt"), b"12345").expect("fichier");
    fs::write(dir.join("A.txt"), b"1").expect("fichier");
    fs::create_dir(dir.join("zeta")).expect("répertoire");
    fs::create_dir(dir.join("Alpha")).expect("répertoire");
    symlink(dir.join("zeta"), dir.join("lien")).expect("lien");

    let list = listing(Some(&dir)).await;
    assert_eq!(list.path, Some(text(&dir)));
    assert_eq!(list.parent, dir.parent().map(text), "parent canonique");
    assert!(!list.truncated);
    let summary: Vec<_> = list
        .entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.kind, entry.size))
        .collect();
    assert_eq!(
        summary,
        [
            ("Alpha", EntryKind::Directory, None),
            ("zeta", EntryKind::Directory, None),
            ("A.txt", EntryKind::File, Some(1)),
            ("b.txt", EntryKind::File, Some(5)),
            ("lien", EntryKind::Link, None),
        ]
    );
    assert_eq!(list.entries[3].path, text(&dir.join("b.txt")));
    assert!(list.entries[3].modified.is_some());

    // Un répertoire lien se liste sous son chemin canonique.
    let through = listing(Some(&dir.join("lien"))).await;
    assert_eq!(through.path, Some(text(&dir.join("zeta"))));

    // Les racines, puis la racine elle-même, sans parent.
    let roots = listing(None).await;
    assert_eq!(roots.path, None);
    assert_eq!(roots.entries.len(), 1);
    assert_eq!(roots.entries[0].path, "/");
    let root = listing(Some(Path::new("/"))).await;
    assert_eq!(root.parent, None);

    // Un fichier ou un absent ne se listent pas.
    assert_eq!(
        failure(
            request(FilesRequest::List {
                path: Some(text(&dir.join("b.txt")))
            })
            .await
        ),
        FilesErrorCode::NotADirectory
    );
    assert_eq!(
        failure(
            request(FilesRequest::List {
                path: Some(text(&dir.join("absent")))
            })
            .await
        ),
        FilesErrorCode::NotFound
    );
}

#[tokio::test]
async fn une_liste_demesuree_est_tronquee_et_le_dit() {
    let (_guard, dir) = workdir();
    let count = rmm_protocol::files::MAX_LISTING_ENTRIES + 3;
    for index in 0..count {
        fs::write(dir.join(format!("f{index:05}")), b"").expect("fichier");
    }
    let list = listing(Some(&dir)).await;
    assert!(list.truncated);
    assert_eq!(list.entries.len(), rmm_protocol::files::MAX_LISTING_ENTRIES);
    assert_eq!(list.entries[0].name, "f00000");
}

#[tokio::test]
async fn creer_et_supprimer_sans_recursion_ni_lien() {
    let (_guard, dir) = workdir();
    let created = dir.join("nouveau");
    assert_eq!(
        request(FilesRequest::CreateDirectory {
            path: text(&created)
        })
        .await,
        FilesResponse::Created {
            path: text(&created)
        }
    );
    assert!(created.is_dir());
    assert_eq!(
        failure(
            request(FilesRequest::CreateDirectory {
                path: text(&created)
            })
            .await
        ),
        FilesErrorCode::AlreadyExists
    );
    // Pas de création en cascade.
    assert_eq!(
        failure(
            request(FilesRequest::CreateDirectory {
                path: text(&dir.join("x/y"))
            })
            .await
        ),
        FilesErrorCode::NotFound
    );

    fs::write(created.join("f.txt"), b"x").expect("fichier");
    assert_eq!(
        failure(
            request(FilesRequest::Delete {
                path: text(&created)
            })
            .await
        ),
        FilesErrorCode::NotEmpty
    );
    assert!(created.join("f.txt").exists());

    let link = dir.join("lien");
    symlink(&created, &link).expect("lien");
    assert_eq!(
        failure(request(FilesRequest::Delete { path: text(&link) }).await),
        FilesErrorCode::IsLink
    );
    assert!(link.exists());

    assert_eq!(
        request(FilesRequest::Delete {
            path: text(&created.join("f.txt"))
        })
        .await,
        FilesResponse::Deleted {
            path: text(&created.join("f.txt"))
        }
    );
    assert!(matches!(
        request(FilesRequest::Delete {
            path: text(&created)
        })
        .await,
        FilesResponse::Deleted { .. }
    ));
    assert!(!created.exists());
    assert_eq!(
        failure(request(FilesRequest::Delete { path: "/".into() }).await),
        FilesErrorCode::InvalidPath
    );
}

/// Reprise juste après une coupure : la nouvelle demande du même transfert annule l'exécution en
/// cours et prend la place dès qu'elle l'a rendue (jamais `busy` tant que l'ancienne s'arrête).
#[tokio::test]
async fn une_reprise_supplante_l_execution_en_cours_du_meme_transfert() {
    let transfer_id = TransferId::new_random();
    let first_cancel = CancellationToken::new();
    let first = take_turn(transfer_id, first_cancel.clone(), Duration::from_secs(5))
        .await
        .expect("premier tour");
    let second_cancel = CancellationToken::new();
    let second = tokio::spawn(take_turn(
        transfer_id,
        second_cancel.clone(),
        Duration::from_secs(5),
    ));
    tokio::time::timeout(Duration::from_secs(5), first_cancel.cancelled())
        .await
        .expect("l'exécution en cours est annulée");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !second.is_finished(),
        "la reprise attend que l'ancienne rende la main"
    );
    drop(first);
    let second = tokio::time::timeout(Duration::from_secs(5), second)
        .await
        .expect("tour dans le délai")
        .expect("tâche")
        .expect("la reprise prend la place");
    assert!(!second_cancel.is_cancelled());
    drop(second);
    // Place rendue : un transfert suivant passe aussitôt.
    let again = take_turn(
        transfer_id,
        CancellationToken::new(),
        Duration::from_millis(100),
    )
    .await;
    assert!(again.is_ok());
}

/// Une exécution qui ne s'arrête pas : la reprise renonce dans le délai, avec `busy`.
#[tokio::test]
async fn une_execution_qui_ne_s_arrete_pas_rend_la_reprise_busy() {
    let transfer_id = TransferId::new_random();
    let stuck = take_turn(
        transfer_id,
        CancellationToken::new(),
        Duration::from_secs(5),
    )
    .await
    .expect("premier tour");
    let error = take_turn(
        transfer_id,
        CancellationToken::new(),
        Duration::from_millis(100),
    )
    .await
    .err()
    .expect("busy");
    assert_eq!(error.code, FilesErrorCode::Busy);
    drop(stuck);
    let again = take_turn(
        transfer_id,
        CancellationToken::new(),
        Duration::from_millis(100),
    )
    .await;
    assert!(again.is_ok(), "la place est rendue");
}

/// Jambe dont le relais ne lit plus rien à partir du premier morceau (spectateur disparu sans
/// fermeture) : tout envoi reste alors en attente, contrôles compris.
#[derive(Default)]
struct StalledLeg {
    stalled: bool,
}

#[async_trait]
impl Leg for StalledLeg {
    async fn send(&mut self, frame: RelayFrame) -> Result<(), LegLost> {
        self.stalled |= matches!(frame, RelayFrame::Data(_));
        if self.stalled {
            std::future::pending::<()>().await;
        }
        Ok(())
    }

    async fn recv(&mut self) -> Option<RelayFrame> {
        std::future::pending().await
    }

    async fn close(&mut self, _reason: &str) {}
}

/// Récupération bloquée sur l'envoi d'un morceau : l'annulation (reprise, `CloseChannel`)
/// l'interrompt quand même.
#[tokio::test]
async fn une_recuperation_bloquee_sur_le_relais_s_interrompt_a_l_annulation() {
    let (_guard, dir) = workdir();
    let source = dir.join("gros.bin");
    fs::write(&source, content(3 * rmm_protocol::files::FILE_CHUNK_BYTES)).expect("source");
    let prepared = prepare(FLAVOR, &order(TransferDirection::FromAgent, &source, None)).await;
    let cancel = CancellationToken::new();
    let task = {
        let cancel = cancel.clone();
        tokio::spawn(async move {
            let origin = CloseOrigin::default();
            drive(prepared, &mut StalledLeg::default(), &cancel, &origin).await
        })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!task.is_finished(), "bloquée sur le relais");
    cancel.cancel();
    let status = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("interrompue dans le délai")
        .expect("tâche");
    assert_eq!(status, TransferStatus::Interrupted { received: 0 });
}

/// Clic « Terminer » de l'utilisateur du poste : l'origine d'abord, puis le jeton, comme
/// `Activity::close_by_user`.
fn end_from_tray(origin: &CloseOrigin, cancel: &CancellationToken) {
    origin.set_by_user();
    cancel.cancel();
}

/// Attend que le poste ait vraiment écrit des octets dans le temporaire.
async fn part_written(dir: &Path) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !parts(dir)
            .iter()
            .any(|part| fs::metadata(part).is_ok_and(|metadata| metadata.len() > 0))
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("octets écrits dans le délai");
}

/// #288 : la fin demandée par l'utilisateur du poste est un abandon, pas une coupure. La console
/// reçoit `failed` (elle ne reprend pas) et rien ne reste sur le disque.
#[tokio::test]
async fn la_fin_par_l_utilisateur_du_poste_abandonne_un_envoi() {
    let (_guard, dir) = workdir();
    let data = content(400_000);
    let target = dir.join("refuse.bin");
    let order = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));
    let (cancel, origin) = (CancellationToken::new(), CloseOrigin::default());
    let (mut viewer, task) = start_with(
        prepare(FLAVOR, &order).await,
        cancel.clone(),
        origin.clone(),
    );
    viewer.control().await;
    send_all(&viewer, &data[..100_000], 50_000).await;
    // Des octets sont sur le disque : une simple coupure les garderait.
    part_written(&dir).await;
    end_from_tray(&origin, &cancel);

    let status = task.await.expect("tâche");
    assert!(is_ended(&status), "{status:?}");
    let FilesControl::Failed { error } = viewer.control().await else {
        panic!("échec attendu");
    };
    assert_eq!(error.code, FilesErrorCode::CancelledByUser);
    assert!(parts(&dir).is_empty(), "aucun fichier partiel");
    assert!(!target.exists());
}

#[tokio::test]
async fn la_fin_par_l_utilisateur_du_poste_abandonne_une_recuperation() {
    let (_guard, dir) = workdir();
    let source = dir.join("gros.bin");
    fs::write(&source, content(3 * rmm_protocol::files::FILE_CHUNK_BYTES)).expect("source");
    let prepared = prepare(FLAVOR, &order(TransferDirection::FromAgent, &source, None)).await;
    let (cancel, origin) = (CancellationToken::new(), CloseOrigin::default());
    // Avant le premier morceau : l'annulation passe avant la lecture (`biased`).
    end_from_tray(&origin, &cancel);
    let (mut viewer, task) = start_with(prepared, cancel, origin);
    assert!(matches!(viewer.control().await, FilesControl::Ready { .. }));
    let (received, end) = viewer.data_until_control().await;
    assert!(received.is_empty());
    let FilesControl::Failed { error } = end else {
        panic!("échec attendu : {end:?}");
    };
    assert_eq!(error.code, FilesErrorCode::CancelledByUser);
    let status = task.await.expect("tâche");
    assert!(is_ended(&status), "{status:?}");
}

/// Contexte d'un transfert dont le relais est injoignable.
fn unreachable_relay(cancel: CancellationToken, origin: CloseOrigin) -> ChannelContext {
    let (outbox, _messages) = crate::Outbox::channel();
    ChannelContext {
        connector: crate::tls::PinnedConnector::new([0; 32], Duration::from_secs(1))
            .expect("connecteur"),
        cancel,
        outbox,
        origin,
    }
}

/// #288 : la console peut ne pas avoir reçu `failed` (ici, jambe jamais ouverte). Sa reprise du même
/// transfert est refusée par l'agent ; un autre transfert, lui, n'est pas concerné.
#[tokio::test]
async fn un_transfert_arrete_par_l_utilisateur_du_poste_ne_se_reprend_pas() {
    let (_guard, dir) = workdir();
    let data = content(1_000);
    let mut order = order(
        TransferDirection::ToAgent,
        &dir.join("refuse.bin"),
        Some(digest_of(&data)),
    );
    order.relay.url = "wss://127.0.0.1:1/relay".into();
    let (cancel, origin) = (CancellationToken::new(), CloseOrigin::default());
    end_from_tray(&origin, &cancel);
    let ended = run_transfer(order.clone(), unreachable_relay(cancel, origin)).await;
    assert!(is_ended(&ended.status), "{:?}", ended.status);
    assert!(parts(&dir).is_empty());

    let fresh = || unreachable_relay(CancellationToken::new(), CloseOrigin::default());
    let resumed = run_transfer(order.clone(), fresh()).await;
    assert!(is_ended(&resumed.status), "{:?}", resumed.status);
    assert!(parts(&dir).is_empty());

    order.transfer_id = TransferId::new_random();
    let other = run_transfer(order, fresh()).await;
    assert!(
        matches!(other.status, TransferStatus::Interrupted { .. }),
        "{:?}",
        other.status
    );
}

/// Le relais ne lit plus : `failed` ne part pas, mais la fin par l'utilisateur reste bornée.
#[tokio::test]
async fn la_fin_par_l_utilisateur_est_bornee_quand_le_relais_ne_lit_plus() {
    let (_guard, dir) = workdir();
    let source = dir.join("gros.bin");
    fs::write(&source, content(3 * rmm_protocol::files::FILE_CHUNK_BYTES)).expect("source");
    let prepared = prepare(FLAVOR, &order(TransferDirection::FromAgent, &source, None)).await;
    let (cancel, origin) = (CancellationToken::new(), CloseOrigin::default());
    let task = {
        let (cancel, origin) = (cancel.clone(), origin.clone());
        tokio::spawn(
            async move { drive(prepared, &mut StalledLeg::default(), &cancel, &origin).await },
        )
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!task.is_finished(), "bloquée sur le relais");
    end_from_tray(&origin, &cancel);
    let status = tokio::time::timeout(CLOSE_WAIT + Duration::from_secs(3), task)
        .await
        .expect("finie dans le délai")
        .expect("tâche");
    assert!(is_ended(&status), "{status:?}");
}

/// Clic une fois toutes les données passées (ici, fichier vide : aucune attente de données) : rien
/// n'est mis en place.
#[tokio::test]
async fn la_fin_par_l_utilisateur_vaut_encore_quand_tout_est_recu() {
    let (_guard, dir) = workdir();
    let target = dir.join("vide.bin");
    let order = order(TransferDirection::ToAgent, &target, Some(digest_of(&[])));
    let (cancel, origin) = (CancellationToken::new(), CloseOrigin::default());
    end_from_tray(&origin, &cancel);
    let (_viewer, task) = start_with(prepare(FLAVOR, &order).await, cancel, origin);
    let status = task.await.expect("tâche");
    assert!(is_ended(&status), "{status:?}");
    assert!(!target.exists());
    assert!(parts(&dir).is_empty());
}

/// Clic pendant la synchronisation finale : l'origine est relue juste avant la mise en place.
#[tokio::test]
async fn la_mise_en_place_relit_la_fin_par_l_utilisateur() {
    let (_guard, dir) = workdir();
    let data = content(1_000);
    let target = dir.join("refuse.bin");
    let order = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));
    let Prepared::Upload(mut upload) = prepare(FLAVOR, &order).await else {
        panic!("réception attendue");
    };
    upload.write(&data).expect("écriture");
    let origin = CloseOrigin::default();
    origin.set_by_user();
    let result = upload.commit(&origin);
    assert!(
        matches!(result, Err(CommitError::EndedByUser)),
        "{result:?}"
    );
    assert!(!target.exists());
    assert!(parts(&dir).is_empty());
}

/// Moment du clic de l'utilisateur sur une jambe déjà coupée.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Click {
    Never,
    /// Pendant l'envoi de `ready`, qui échoue.
    OnReady,
    /// Pendant la fermeture de la jambe.
    OnClose,
}

/// Jambe qui remet un morceau puis se coupe, avec un clic de l'utilisateur à un moment choisi.
struct CutLeg {
    chunk: Option<Vec<u8>>,
    click: Click,
    origin: CloseOrigin,
}

#[async_trait]
impl Leg for CutLeg {
    async fn send(&mut self, _frame: RelayFrame) -> Result<(), LegLost> {
        if self.click == Click::OnReady {
            self.origin.set_by_user();
            return Err(LegLost);
        }
        Ok(())
    }

    async fn recv(&mut self) -> Option<RelayFrame> {
        self.chunk.take().map(RelayFrame::Data)
    }

    async fn close(&mut self, _reason: &str) {
        if self.click == Click::OnClose {
            self.origin.set_by_user();
        }
    }
}

/// #288 : une coupure garde le temporaire pour la reprise ; un clic tardif (à l'échec de `ready`, ou
/// pendant la fermeture de la jambe) le supprime et rend la fin définitive.
#[tokio::test]
async fn un_clic_tardif_sur_une_jambe_coupee_rend_la_fin_definitive() {
    for click in [Click::OnReady, Click::OnClose] {
        let (_guard, dir) = workdir();
        let data = content(1_000);
        let target = dir.join("refuse.bin");
        let mut order = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));
        let id = order.transfer_id;
        let cancel = CancellationToken::new();
        let leg = |chunk: &[u8], click| CutLeg {
            chunk: Some(chunk.to_vec()),
            click,
            origin: CloseOrigin::default(),
        };

        // Vraie coupure : 400 octets gardés, reprise permise.
        let mut cut = leg(&data[..400], Click::Never);
        let origin = cut.origin.clone();
        let prepared = prepare(FLAVOR, &order).await;
        let status = run_on_leg(prepared, &mut cut, id, &cancel, &origin).await;
        assert_eq!(status, TransferStatus::Interrupted { received: 400 });
        assert_eq!(parts(&dir).len(), 1);
        assert!(!ended_by_user(id));

        // Reprise, coupée elle aussi, avec le clic.
        order.resume_from = 1_000;
        let mut cut = leg(&data[400..500], click);
        let origin = cut.origin.clone();
        let prepared = prepare(FLAVOR, &order).await;
        let status = run_on_leg(prepared, &mut cut, id, &cancel, &origin).await;
        assert!(is_ended(&status), "{status:?}");
        assert!(parts(&dir).is_empty(), "aucun fichier partiel");
        assert!(ended_by_user(id), "reprise refusée");
    }
}

/// #371 : le fichier est déjà en place quand l'utilisateur clique (jambe coupée avant que la console
/// ait reçu `done`). La reprise ne doit pas lui répondre `cancelled_by_user`.
#[tokio::test]
async fn un_clic_apres_la_mise_en_place_ne_marque_pas_le_transfert_arrete() {
    let (_guard, dir) = workdir();
    let data = content(1_000);
    let target = dir.join("en-place.bin");
    let order = order(TransferDirection::ToAgent, &target, Some(digest_of(&data)));
    let id = order.transfer_id;
    let origin = CloseOrigin::default();
    let mut leg = CutLeg {
        chunk: Some(data.clone()),
        click: Click::OnClose,
        origin: origin.clone(),
    };
    let prepared = prepare(FLAVOR, &order).await;
    let status = run_on_leg(prepared, &mut leg, id, &CancellationToken::new(), &origin).await;
    assert!(
        matches!(status, TransferStatus::Completed { .. }),
        "{status:?}"
    );
    assert_eq!(fs::read(&target).expect("fichier en place"), data);
    assert!(!ended_by_user(id), "le transfert n'a pas été arrêté");
}

/// Jambe dont le relais ne lit plus au moment du `done`.
#[derive(Default)]
struct DeafAtDone {
    chunks: Vec<Vec<u8>>,
    reached: Arc<tokio::sync::Notify>,
}

#[async_trait]
impl Leg for DeafAtDone {
    async fn send(&mut self, frame: RelayFrame) -> Result<(), LegLost> {
        if let RelayFrame::Control(json) = &frame
            && matches!(
                FilesControl::parse_from(json, LegRole::Agent),
                Ok(FilesControl::Done { .. })
            )
        {
            self.reached.notify_one();
            std::future::pending::<()>().await;
        }
        Ok(())
    }

    async fn recv(&mut self) -> Option<RelayFrame> {
        match self.chunks.pop() {
            Some(chunk) => Some(RelayFrame::Data(chunk)),
            None => std::future::pending().await,
        }
    }

    async fn close(&mut self, _reason: &str) {}
}

/// #371 : le `done` bloqué cède au clic de l'utilisateur (ou à la reprise), dans les deux sens.
#[tokio::test]
async fn un_done_bloque_sur_le_relais_cede_a_l_annulation() {
    for direction in [TransferDirection::ToAgent, TransferDirection::FromAgent] {
        let (_guard, dir) = workdir();
        let data = content(1_000);
        let path = dir.join("fichier.bin");
        let (expected, chunks) = match direction {
            TransferDirection::ToAgent => (Some(digest_of(&data)), vec![data.clone()]),
            TransferDirection::FromAgent => {
                fs::write(&path, &data).expect("source");
                (None, Vec::new())
            }
        };
        let prepared = prepare(FLAVOR, &order(direction, &path, expected)).await;
        let mut leg = DeafAtDone {
            chunks,
            ..DeafAtDone::default()
        };
        let reached = Arc::clone(&leg.reached);
        let (cancel, origin) = (CancellationToken::new(), CloseOrigin::default());
        let task = {
            let (cancel, origin) = (cancel.clone(), origin.clone());
            tokio::spawn(async move { drive(prepared, &mut leg, &cancel, &origin).await })
        };
        tokio::time::timeout(Duration::from_secs(5), reached.notified())
            .await
            .expect("`done` en cours d'envoi");
        end_from_tray(&origin, &cancel);
        let status = tokio::time::timeout(CLOSE_WAIT + Duration::from_secs(3), task)
            .await
            .expect("finie dans le délai")
            .expect("tâche");
        assert!(
            matches!(status, TransferStatus::Completed { .. }),
            "{status:?}"
        );
    }
}

/// #371 : sans aucune annulation, le dernier contrôle est quand même borné (horloge figée).
#[tokio::test(start_paused = true)]
async fn le_dernier_controle_est_borne_sans_annulation() {
    let mut leg = DeafAtDone::default();
    let control = FilesControl::Done {
        path: "/tmp/fichier.bin".into(),
        digest: digest_of(&[]),
    };
    let started = tokio::time::Instant::now();
    tokio::time::timeout(
        CONCLUDE_WAIT * 2,
        conclude(&mut leg, control, &CancellationToken::new()),
    )
    .await
    .expect("borné");
    assert!(started.elapsed() >= CONCLUDE_WAIT);
}
