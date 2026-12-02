//! Agent Android (lot 13 ; ADR 0020) : le cœur de l'agent (`rmm-agent`), chargé par JNI dans
//! l'application Java (`android/`).
//!
//! Le téléphone est **un agent comme les autres** : même poignée de main signée, même certificat
//! épinglé, même relais, mêmes tuiles JPEG que les autres systèmes. Ce qui change, c'est qu'il n'y a
//! pas de service système : l'application tient un service de premier plan (`specialUse`) qui garde
//! la liaison, et Android impose l'accord de l'utilisateur à chaque prise en main.
//!
//! - [`enroll`] : lien du QR code d'enrôlement (`rmm-enroll:v1?…`) et saisie manuelle ;
//! - [`qr`] : lecture de ce QR code dans les images de la caméra (scan dans l'application) ;
//! - [`session`] : machine à états de la prise en main (demande, accord, vue seule, pause) ;
//! - [`gesture`] : entrées du technicien → gestes du service d'accessibilité ;
//! - [`capture`] : images de `MediaProjection` → chaîne de capture de `rmm-desktop` ;
//! - [`device`] : description du téléphone et inventaire réduit ;
//! - [`help`] : demande d'aide de l'utilisateur (accueil, fin de session) ;
//! - [`update`] : mise à jour de l'application (APK vérifié, installation confirmée par
//!   l'utilisateur) ;
//! - [`platform`] : la [`rmm_agent::Platform`] Android ;
//! - [`host`] : ce que le cœur demande à Java ; [`bridge`] : le pont JNI ; [`runtime`] : vie de l'agent ;
//!   [`logcat`] : journal.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate.
#![cfg_attr(test, allow(clippy::expect_used))]

pub mod bridge;
pub mod capture;
pub mod device;
pub mod enroll;
pub mod gesture;
pub mod help;
pub mod host;
pub mod logcat;
pub mod platform;
pub mod qr;
pub mod runtime;
pub mod session;
pub mod update;
