//! Installation d'un paquet `.pkg` déployé par le serveur (lot 5 sur macOS).
//!
//! Le chemin d'un ordre (`PackageSource::Pkg`) :
//! 1. [`ArtifactFile`] reçoit les octets téléchargés (par la colle, avec le certificat épinglé du
//!    canal de contrôle) dans [`crate::PACKAGE_CACHE_DIR`] ; il refuse tout octet au-delà de la
//!    taille annoncée et calcule le SHA-256 au fil de l'eau ;
//! 2. [`ArtifactFile::finish`] vérifie **taille et empreinte** : un écart supprime le fichier et
//!    l'ordre finit en `IntegrityError`, **rien n'est exécuté** (CDC §4.3 mécanisme 8) ;
//! 3. [`run_installer`] lance `installer -pkg <fichier> -target /` dans un groupe de processus à lui
//!    (tué en entier au délai dépassé ou à l'annulation), et garde la fin de sa sortie
//!    ([`LOG_TAIL_BYTES`] au plus).

mod artifact;
mod installer;

pub use artifact::{ArtifactError, ArtifactFile, VerifiedPackage};
pub use installer::{
    CancelFlag, EXTENSION, INSTALLER, InstallOutcome, Installer, LOG_TAIL_BYTES, run_installer,
};
