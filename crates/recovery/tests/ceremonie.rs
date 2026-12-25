//! Cérémonies de la clé de secours, du serveur (joué par le test) à l'annonce signée.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ed25519_dalek::SigningKey;
use rmm_protocol::transition::{
    EnrollmentRequest, IdentityState, RecoveryEnrollment, SignedTransition, TransitionContent,
    TransitionKind, TransitionReason, TransitionRequest, decode_document,
};
use rmm_recovery::{Confirmation, Custody, RecoveryPublicKey, Register, ToolError};

const FIRST: u64 = 1_800_000_000;

fn server_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn write(path: &Path, value: &impl serde::Serialize) {
    std::fs::write(path, serde_json::to_vec(value).expect("JSON")).expect("écriture");
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> T {
    decode_document(&std::fs::read(path).expect("lecture")).expect("document")
}

/// Une clé de secours créée par l'outil : fichier public et ligne privée.
struct Recovery {
    public_file: PathBuf,
    public: [u8; 32],
    private: Vec<u8>,
}

/// Un gardien, son répertoire et sa clé, déjà inscrite pour le serveur (certificat 0xa1, clé 1).
struct Ceremony {
    dir: tempfile::TempDir,
    recovery: Recovery,
    state: IdentityState,
}

fn create_key(dir: &Path, name: &str) -> Recovery {
    let public_file = dir.join(name);
    let mut private = Vec::new();
    rmm_recovery::init(Custody::Separate, &public_file, &mut private).expect("création");
    let public: RecoveryPublicKey = read(&public_file);
    Recovery {
        public_file,
        public: public.recovery_public_key,
        private,
    }
}

fn digits(value: &[u8; 32]) -> Option<String> {
    Some(hex::encode(value)[..16].to_owned())
}

/// Recopie exacte des valeurs nouvelles de `next`.
fn confirm(current: &IdentityState, next: &IdentityState) -> Confirmation {
    let changed = |before: &[u8; 32], after: &[u8; 32]| {
        if before == after { None } else { digits(after) }
    };
    Confirmation {
        certificate: changed(&current.certificate_sha256, &next.certificate_sha256),
        server_key: changed(&current.server_public_key, &next.server_public_key),
        recovery_key: changed(&current.recovery_public_key, &next.recovery_public_key),
    }
}

impl Ceremony {
    fn enrolled() -> Self {
        let dir = tempfile::tempdir().expect("répertoire");
        let recovery = create_key(dir.path(), "secours.json");
        let state = IdentityState {
            certificate_sha256: [0xa1; 32],
            server_public_key: server_key(1).verifying_key().to_bytes(),
            recovery_public_key: recovery.public,
        };
        let ceremony = Self {
            dir,
            recovery,
            state,
        };
        let request = EnrollmentRequest::prepare(state, &server_key(1)).expect("demande");
        write(&ceremony.path("inscription.json"), &request);
        rmm_recovery::enroll(
            &ceremony.path("inscription.json"),
            &ceremony.register(),
            &ceremony.path("inscription-signee.json"),
            &Confirmation {
                certificate: digits(&state.certificate_sha256),
                server_key: digits(&state.server_public_key),
                recovery_key: None,
            },
            &mut ceremony.recovery.private.as_slice(),
        )
        .expect("inscription");
        ceremony
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn register(&self) -> PathBuf {
        self.path("registre.json")
    }

    /// Prochain couple du serveur : certificat 0xa2, clé 2.
    fn next(&self) -> IdentityState {
        IdentityState {
            certificate_sha256: [0xa2; 32],
            server_public_key: server_key(2).verifying_key().to_bytes(),
            ..self.state
        }
    }

    fn request(
        &self,
        reason: TransitionReason,
        kind: TransitionKind,
        generation: u64,
        next: Option<IdentityState>,
    ) -> TransitionRequest {
        let next_key = (kind == TransitionKind::Switch).then(|| server_key(2));
        TransitionRequest::prepare(
            reason,
            TransitionContent {
                generation,
                kind,
                current: self.state,
                next,
            },
            &server_key(1),
            next_key.as_ref(),
        )
        .expect("demande")
    }

    fn switch(&self, generation: u64) -> TransitionRequest {
        self.request(
            TransitionReason::Incident,
            TransitionKind::Switch,
            generation,
            Some(self.next()),
        )
    }

    /// Signe et relit l'annonce ; `output` doit être neuf.
    fn sign(
        &self,
        request: &impl serde::Serialize,
        output: &str,
        confirmation: &Confirmation,
        private: &[u8],
    ) -> Result<SignedTransition, ToolError> {
        write(&self.path("demande.json"), request);
        rmm_recovery::sign(
            &self.path("demande.json"),
            &self.register(),
            &self.path(output),
            confirmation,
            &mut &private[..],
        )?;
        Ok(read(&self.path(output)))
    }
}

#[test]
fn de_l_inscription_a_deux_transitions_successives() {
    let ceremony = Ceremony::enrolled();
    let enrollment: RecoveryEnrollment = read(&ceremony.path("inscription-signee.json"));
    enrollment
        .verify(
            &ceremony.state.certificate_sha256,
            &ceremony.state.server_public_key,
        )
        .expect("inscription valide pour l'agent");

    let next = ceremony.next();
    let first = ceremony
        .sign(
            &ceremony.switch(FIRST),
            "annonce-1.json",
            &confirm(&ceremony.state, &next),
            &ceremony.recovery.private,
        )
        .expect("première transition");
    first
        .verify(&ceremony.state, None)
        .expect("annonce valide pour l'agent");

    // La suivante part du couple 2 : l'outil l'admet, puisqu'il l'a signé.
    let after = IdentityState {
        certificate_sha256: [0xa3; 32],
        server_public_key: server_key(3).verifying_key().to_bytes(),
        ..next
    };
    let request = TransitionRequest::prepare(
        TransitionReason::Suspicion,
        TransitionContent {
            generation: FIRST + 1,
            kind: TransitionKind::Switch,
            current: next,
            next: Some(after),
        },
        &server_key(2),
        Some(&server_key(3)),
    )
    .expect("demande");
    ceremony
        .sign(
            &request,
            "annonce-2.json",
            &confirm(&next, &after),
            &ceremony.recovery.private,
        )
        .expect("seconde transition")
        .verify(&next, Some(FIRST))
        .expect("annonce valide pour l'agent");
}

#[test]
fn une_annulation_et_un_changement_de_cle_de_secours_se_signent() {
    let ceremony = Ceremony::enrolled();
    ceremony
        .sign(
            &ceremony.request(
                TransitionReason::Incident,
                TransitionKind::Cancel,
                FIRST,
                None,
            ),
            "annulation.json",
            &Confirmation::default(),
            &ceremony.recovery.private,
        )
        .expect("annulation")
        .verify(&ceremony.state, None)
        .expect("annulation valide");

    let new_key = create_key(ceremony.dir.path(), "secours-2.json");
    let next = IdentityState {
        recovery_public_key: new_key.public,
        ..ceremony.state
    };
    let request = ceremony.request(
        TransitionReason::OperatorChange,
        TransitionKind::RecoveryChange,
        FIRST + 1,
        Some(next),
    );
    let confirmation = confirm(&ceremony.state, &next);
    // L'ancienne clé seule, ou la nouvelle seule, ne suffit pas.
    for private in [&ceremony.recovery.private, &new_key.private] {
        assert!(matches!(
            ceremony.sign(&request, "refus.json", &confirmation, private),
            Err(ToolError::PrivateKeyMismatch)
        ));
    }
    let both = [
        ceremony.recovery.private.as_slice(),
        new_key.private.as_slice(),
    ]
    .concat();
    ceremony
        .sign(&request, "changement.json", &confirmation, &both)
        .expect("changement")
        .verify(&ceremony.state, Some(FIRST))
        .expect("changement valide");
}

/// Aucune demande refusée ne laisse d'annonce ni ne modifie le registre.
#[test]
fn les_demandes_piegees_sont_refusees_sans_rien_ecrire() {
    let ceremony = Ceremony::enrolled();
    let next = ceremony.next();
    let good = confirm(&ceremony.state, &next);
    ceremony
        .sign(
            &ceremony.switch(FIRST),
            "annonce.json",
            &good,
            &ceremony.recovery.private,
        )
        .expect("première signature");
    let register = std::fs::read(ceremony.register()).expect("registre");
    let refused = |request: &TransitionRequest, confirmation: &Confirmation| {
        let error = ceremony
            .sign(
                request,
                "refus.json",
                confirmation,
                &ceremony.recovery.private,
            )
            .expect_err("refus attendu");
        assert!(!ceremony.path("refus.json").exists());
        assert_eq!(
            std::fs::read(ceremony.register()).expect("registre"),
            register
        );
        error
    };

    // Même génération, ou plus ancienne.
    for generation in [FIRST, FIRST - 1] {
        assert!(matches!(
            refused(&ceremony.switch(generation), &good),
            ToolError::StaleGeneration(_)
        ));
    }
    // Un autre serveur, pourtant correctement signé par ses propres clés.
    let stranger = IdentityState {
        server_public_key: server_key(9).verifying_key().to_bytes(),
        ..ceremony.state
    };
    let foreign = TransitionRequest::prepare(
        TransitionReason::Incident,
        TransitionContent {
            generation: FIRST + 1,
            kind: TransitionKind::Switch,
            current: stranger,
            next: Some(next),
        },
        &server_key(9),
        Some(&server_key(2)),
    )
    .expect("demande");
    assert!(matches!(refused(&foreign, &good), ToolError::UnknownState));
    // Contenu modifié après signature.
    let mut altered = ceremony.switch(FIRST + 1);
    altered
        .content
        .next
        .as_mut()
        .expect("suivant")
        .certificate_sha256 = [0xee; 32];
    assert!(matches!(refused(&altered, &good), ToolError::Transition(_)));
    // Changement d'exploitant qui garde la clé de secours.
    let operator = ceremony.request(
        TransitionReason::OperatorChange,
        TransitionKind::Switch,
        FIRST + 1,
        Some(next),
    );
    assert!(matches!(
        refused(&operator, &good),
        ToolError::OperatorChangeKeepsRecoveryKey
    ));

    // Recopie absente, trop courte, fausse, ou d'une valeur qui ne change pas.
    let request = ceremony.switch(FIRST + 1);
    let with_certificate = |certificate: Option<String>| Confirmation {
        certificate,
        ..good.clone()
    };
    assert!(matches!(
        refused(&request, &with_certificate(None)),
        ToolError::MissingConfirmation(_)
    ));
    for typed in ["a2a2a2a2a2a2a2a", "a2a2a2a2a2a2a2a3", ""] {
        assert!(matches!(
            refused(&request, &with_certificate(Some(typed.into()))),
            ToolError::ConfirmationMismatch(_)
        ));
    }
    let extra = Confirmation {
        recovery_key: digits(&ceremony.state.recovery_public_key),
        ..good.clone()
    };
    assert!(matches!(
        refused(&request, &extra),
        ToolError::UnexpectedConfirmation(_)
    ));

    // Fichier trop grand.
    let mut oversized = serde_json::to_vec(&request).expect("JSON");
    oversized.resize(5000, b' ');
    std::fs::write(ceremony.path("demande.json"), oversized).expect("écriture");
    assert!(matches!(
        rmm_recovery::show_request(&ceremony.path("demande.json"), &ceremony.register()),
        Err(ToolError::Document(..))
    ));
}

#[test]
fn une_sortie_existante_n_est_pas_ecrasee_et_ne_consomme_pas_de_generation() {
    let ceremony = Ceremony::enrolled();
    std::fs::write(ceremony.path("annonce.json"), b"autre chose").expect("écriture");
    let confirmation = confirm(&ceremony.state, &ceremony.next());
    let request = ceremony.switch(FIRST);
    assert!(matches!(
        ceremony.sign(
            &request,
            "annonce.json",
            &confirmation,
            &ceremony.recovery.private
        ),
        Err(ToolError::Io(..))
    ));
    let register: Register = read(&ceremony.register());
    assert_eq!(register.last_generation, None);
    ceremony
        .sign(
            &request,
            "annonce-2.json",
            &confirmation,
            &ceremony.recovery.private,
        )
        .expect("même génération, encore disponible");
}

#[test]
fn l_affichage_dit_ce_qui_change() {
    let ceremony = Ceremony::enrolled();
    write(&ceremony.path("demande.json"), &ceremony.switch(FIRST));
    let text = rmm_recovery::show_request(&ceremony.path("demande.json"), &ceremony.register())
        .expect("affichage");
    assert!(text.contains("TRANSITION"), "{text}");
    assert!(text.contains("2027-01-15T08:00:00Z"), "{text}");
    assert!(text.contains("a2a2 a2a2"), "{text}");
    assert!(
        text.contains("Empreinte du certificat  (NOUVELLE)"),
        "{text}"
    );
    assert!(text.contains("Clé de secours  (inchangée)"), "{text}");
    assert!(text.contains("RECONSTRUIT"), "{text}");

    let card =
        rmm_recovery::card(&ceremony.recovery.public_file, &ceremony.register()).expect("fiche");
    assert!(card.contains("gardien distinct"), "{card}");
}

fn tool(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rmm-recovery"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("lancement");
    let written = child
        .stdin
        .take()
        .expect("entrée standard")
        .write_all(input);
    // L'outil peut finir sans lire l'entrée (mauvais usage) : le tube est alors rompu.
    if let Err(error) = written {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    }
    child.wait_with_output().expect("fin")
}

/// Le binaire : la clé privée ne sort que par la sortie standard de `init`.
#[test]
fn la_cle_privee_ne_fuit_ni_dans_les_fichiers_ni_dans_les_messages() {
    let dir = tempfile::tempdir().expect("répertoire");
    let public = dir.path().join("secours.json");
    let public = public.to_str().expect("chemin");
    let created = tool(&["init", "--custody", "single", "--public", public], b"");
    assert!(created.status.success());
    let line = String::from_utf8(created.stdout).expect("texte");
    let secret = line
        .trim()
        .strip_prefix("RMM-RECOVERY-KEY-1:")
        .expect("préfixe")
        .to_owned();
    assert_eq!(secret.len(), 64);
    assert!(!String::from_utf8_lossy(&created.stderr).contains(&secret));
    assert!(
        !std::fs::read_to_string(public)
            .expect("fichier public")
            .contains(&secret)
    );

    let check = |input: &[u8]| tool(&["check", "--public", public], input);
    assert!(check(line.as_bytes()).status.success());
    // Fin de ligne Windows.
    assert!(
        check(format!("{}\r\n", line.trim()).as_bytes())
            .status
            .success()
    );

    // Copies abîmées : refusées sans citer la clé.
    let truncated = &line.trim()[..line.trim().len() - 2];
    let corrupted = line.replace(&secret[..1], "z");
    let repeated = line.repeat(3);
    for input in [truncated, &corrupted, &secret, &repeated, ""] {
        let refused = check(input.as_bytes());
        assert_eq!(refused.status.code(), Some(1));
        let message = String::from_utf8_lossy(&refused.stderr).into_owned();
        assert!(!message.contains(&secret[..8]), "{message}");
    }
    let other = tool(
        &[
            "init",
            "--custody",
            "separate",
            "--public",
            dir.path().join("autre.json").to_str().expect("chemin"),
        ],
        b"",
    );
    assert_eq!(check(&other.stdout).status.code(), Some(1));
}

#[test]
fn un_mauvais_usage_est_refuse_et_un_fichier_public_n_est_pas_ecrase() {
    let dir = tempfile::tempdir().expect("répertoire");
    let public = dir.path().join("secours.json");
    let public = public.to_str().expect("chemin");
    for args in [
        vec!["init", "--custody", "separate"],
        vec!["init", "--custody", "autre", "--public", public],
        vec![
            "init",
            "--custody",
            "single",
            "--public",
            public,
            "--cle",
            "x",
        ],
        vec![],
    ] {
        let refused = tool(&args, b"");
        assert_eq!(refused.status.code(), Some(2));
        assert!(refused.stdout.is_empty());
    }
    let args = ["init", "--custody", "separate", "--public", public];
    assert!(tool(&args, b"").status.success());
    let again = tool(&args, b"");
    assert_eq!(again.status.code(), Some(1));
    assert!(again.stdout.is_empty(), "aucune clé sans fichier public");
}

/// Décision du commanditaire : gardien distinct par défaut, une seule personne sur choix explicite.
#[test]
fn la_garde_par_defaut_est_un_gardien_distinct_et_s_affiche() {
    let dir = tempfile::tempdir().expect("répertoire");
    for (name, option, declared, message) in [
        ("defaut.json", None, "separate", "gardien distinct"),
        (
            "distinct.json",
            Some("separate"),
            "separate",
            "gardien distinct",
        ),
        ("seule.json", Some("single"), "single", "changer seule"),
    ] {
        let public = dir.path().join(name);
        let mut args = vec!["init", "--public", public.to_str().expect("chemin")];
        if let Some(custody) = option {
            args.extend(["--custody", custody]);
        }
        let created = tool(&args, b"");
        assert!(created.status.success());
        let shown = String::from_utf8_lossy(&created.stderr).into_owned();
        assert!(shown.contains(message), "{shown}");
        let file: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&public).expect("fichier public")).expect("JSON");
        assert_eq!(file["custody"], declared);
    }
}
