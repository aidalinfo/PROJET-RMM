//! Garde-fous sur l'application Java (`android/`), qui n'a pas de banc de test propre : la CI ne la
//! compile que dans la chaîne de l'APK. Ces tests relisent ses sources pour tenir deux invariants de
//! sécurité de la prise en main (ADR 0020) ; la recette sur téléphone reste la preuve du comportement.
//!
//! - **Verrouillage (#86)** : pendant la capture, l'extinction de l'écran est écoutée et coupe la
//!   session par le cœur (`Native.screenLocked`), qui refuse alors tout geste.
//! - **Signal de session sans accessibilité (#87)** : la bordure et la bulle sont des superpositions
//!   du service d'accessibilité ; sans lui, une notification de session de haute importance, avec
//!   « Arrêter », les remplace, et elle est republiée quand le service s'arrête en cours de session.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

use std::path::PathBuf;

fn source(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../android")
        .join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Corps de la méthode Java qui commence par `signature` (jusqu'à son accolade fermante).
fn method<'a>(java: &'a str, signature: &str) -> &'a str {
    let start = java
        .find(signature)
        .unwrap_or_else(|| panic!("méthode absente : {signature}"));
    let body = &java[start..];
    let open = body.find('{').expect("accolade ouvrante");
    let mut depth = 0usize;
    for (index, c) in body[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &body[..open + index + 1];
                }
            }
            _ => {}
        }
    }
    panic!("méthode non fermée : {signature}");
}

#[test]
fn le_verrouillage_coupe_la_session_cote_java() {
    let service = source("src/fr/pulsemyit/rmm/AgentService.java");
    let start = method(&service, "void startCapture(");
    assert!(
        start.contains("Intent.ACTION_SCREEN_OFF"),
        "l'extinction de l'écran est écoutée pendant la capture"
    );
    assert!(
        start.contains("isInteractive()"),
        "écran déjà éteint au démarrage de la capture : coupé aussi"
    );
    let locked = method(&service, "private void onScreenLocked(");
    let signal = locked
        .find("Native.screenLocked()")
        .expect("le cœur est prévenu");
    let stop = locked.find("stopCapture()").expect("la capture s'arrête");
    assert!(
        signal < stop,
        "motif « verrouillage » posé avant l'arrêt de la capture"
    );
    assert!(
        method(&service, "void stopCapture(").contains("unregisterReceiver(screenOff)"),
        "l'écoute s'arrête avec la capture"
    );
    assert!(
        source("src/fr/pulsemyit/rmm/Native.java").contains("static native void screenLocked();")
    );
    assert!(
        service.contains("\"locked\".equals(reason)"),
        "récapitulatif"
    );
}

#[test]
fn sans_accessibilite_la_session_garde_un_signal_et_un_arret() {
    let service = source("src/fr/pulsemyit/rmm/AgentService.java");
    let channels = method(&service, "static void createChannels(");
    let session_channel = channels
        .find("CHANNEL_SESSION,")
        .expect("canal de la session sans superposition");
    assert!(
        channels[session_channel..]
            .split(';')
            .next()
            .is_some_and(|call| call.contains("NotificationManager.IMPORTANCE_HIGH")),
        "canal en importance haute (bandeau), pas IMPORTANCE_LOW"
    );
    let signal = method(&service, "void refreshSessionSignal(");
    assert!(signal.contains("ControlService.instance != null"));
    assert!(signal.contains("CHANNEL_SESSION"));
    assert!(
        signal.contains("addAction(stopAction())"),
        "bouton « Arrêter »"
    );
    assert!(signal.contains("setOngoing(true)"));
    assert!(
        method(&service, "private void onSessionStarted(").contains("refreshSessionSignal()"),
        "publiée à l'ouverture de la session"
    );
    assert!(
        method(&service, "private void onSessionEnded(").contains("refreshSessionSignal()"),
        "retirée à la fin"
    );
    let control = source("src/fr/pulsemyit/rmm/ControlService.java");
    assert!(
        method(&control, "private void release(").contains("AgentService.accessibilityChanged()"),
        "republiée quand le service d'accessibilité s'arrête en session"
    );
    assert!(
        method(&control, "protected void onServiceConnected(")
            .contains("AgentService.accessibilityChanged()"),
        "retirée quand la bordure et la bulle reviennent"
    );
}

#[test]
fn les_nouveaux_textes_existent_en_francais_et_en_anglais() {
    for file in ["res/values/strings.xml", "res/values-en/strings.xml"] {
        let strings = source(file);
        for name in ["channel_session", "notif_session_no_overlay", "end_by_lock"] {
            assert!(
                strings.contains(&format!("<string name=\"{name}\">")),
                "{file} : {name}"
            );
        }
    }
}
