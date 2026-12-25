//! `rmm-recovery` : outil hors ligne de la clé de secours. Voir `rmm_recovery` et l'ADR 0041.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rmm_recovery::{Confirmation, Custody, ToolError};

const USAGE: &str = "usage : rmm-recovery <commande> [options]

À utiliser sur un poste HORS LIGNE, jamais sur le serveur. La clé privée passe par l'entrée et la
sortie standard, chiffrée par `age` ; elle n'est jamais acceptée en argument.

  init [--custody separate|single] --public FICHIER | age --passphrase --output COPIE
        crée la clé. separate (par défaut) : le gardien n'administre pas le serveur ; single : une seule
        personne, qui pourra changer seule l'identité du serveur
  age --decrypt COPIE | rmm-recovery check --public FICHIER
        contrôle qu'une copie est lisible et qu'elle est la bonne
  show-enrollment --request FICHIER
  age --decrypt COPIE | rmm-recovery enroll --request FICHIER --register REGISTRE --output FICHIER
        --confirm-certificate DÉBUT --confirm-server-key DÉBUT
        signe l'inscription de la clé sur les postes et crée le registre
  show --request FICHIER --register REGISTRE
        affiche une demande avant de la signer
  age --decrypt COPIE | rmm-recovery sign --request FICHIER --register REGISTRE --output FICHIER
        [--confirm-certificate DÉBUT] [--confirm-server-key DÉBUT] [--confirm-recovery-key DÉBUT]
        signe la demande. DÉBUT : au moins 16 chiffres hexadécimaux de chaque valeur nouvelle, lus sur
        la machine qui a préparé la demande. Si la clé de secours change, donner les deux clés privées,
        une par ligne
  card --public FICHIER --register REGISTRE
        fiche à imprimer
";

enum Failure {
    Usage(String),
    Tool(ToolError),
}

impl From<ToolError> for Failure {
    fn from(error: ToolError) -> Self {
        Self::Tool(error)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("{message}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Tool(error)) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), Failure> {
    let Some((command, rest)) = args.split_first() else {
        return Err(Failure::Usage("commande absente".into()));
    };
    if matches!(command.as_str(), "-h" | "--help" | "help") {
        return print(USAGE);
    }
    let mut options = Options::parse(rest)?;
    match command.as_str() {
        "init" => {
            let custody = match options.take("--custody") {
                Some(value) => Custody::parse(&value)
                    .ok_or_else(|| Failure::Usage("--custody : separate ou single".into()))?,
                None => Custody::default(),
            };
            let public = options.path("--public")?;
            options.finish()?;
            let mut stdout = std::io::stdout();
            if stdout.is_terminal() {
                return Err(Failure::Usage(
                    "la clé privée s'afficherait à l'écran : redirigez la sortie vers `age`".into(),
                ));
            }
            rmm_recovery::init(custody, &public, &mut stdout)?;
            // Toujours affiché : le mode par défaut ne doit pas être déclaré à l'insu de l'exploitant.
            eprintln!("Garde déclarée : {}.", custody.label());
            match custody {
                Custody::Separate => eprintln!(
                    "Si vous administrez aussi le serveur, ce n'est pas votre cas : confiez cette \
                     création au gardien, ou recommencez avec `--custody single`."
                ),
                Custody::Single => {
                    eprintln!(
                        "Attention : cette personne pourra changer seule l'identité du serveur."
                    );
                }
            }
            eprintln!("Contrôlez maintenant chaque copie avec `rmm-recovery check`.");
            Ok(())
        }
        "check" => {
            let public = options.path("--public")?;
            options.finish()?;
            rmm_recovery::check_copy(&public, &mut std::io::stdin())?;
            print("Copie lisible : c'est bien la clé attendue.\n")
        }
        "show-enrollment" => {
            let request = options.path("--request")?;
            options.finish()?;
            print(&rmm_recovery::show_enrollment(&request)?)
        }
        "show" => {
            let request = options.path("--request")?;
            let register = options.path("--register")?;
            options.finish()?;
            print(&rmm_recovery::show_request(&request, &register)?)
        }
        "card" => {
            let public = options.path("--public")?;
            let register = options.path("--register")?;
            options.finish()?;
            print(&rmm_recovery::card(&public, &register)?)
        }
        "enroll" => signature(options, rmm_recovery::enroll),
        "sign" => signature(options, rmm_recovery::sign),
        other => Err(Failure::Usage(format!("commande inconnue : {other}"))),
    }
}

type Sign = fn(&Path, &Path, &Path, &Confirmation, &mut dyn std::io::Read) -> Result<(), ToolError>;

fn signature(mut options: Options, sign: Sign) -> Result<(), Failure> {
    let request = options.path("--request")?;
    let register = options.path("--register")?;
    let output = options.path("--output")?;
    let confirmation = Confirmation {
        certificate: options.take("--confirm-certificate"),
        server_key: options.take("--confirm-server-key"),
        recovery_key: options.take("--confirm-recovery-key"),
    };
    options.finish()?;
    sign(
        &request,
        &register,
        &output,
        &confirmation,
        &mut std::io::stdin(),
    )?;
    print(&format!("Signé : {}\n", output.display()))
}

fn print(text: &str) -> Result<(), Failure> {
    std::io::stdout()
        .write_all(text.as_bytes())
        .map_err(|error| Failure::Tool(ToolError::Io("sortie standard".into(), error)))
}

/// Options `--nom valeur`, chacune au plus une fois.
struct Options(Vec<(String, String)>);

impl Options {
    fn parse(args: &[String]) -> Result<Self, Failure> {
        let mut options: Vec<(String, String)> = Vec::new();
        for pair in args.chunks(2) {
            let [name, value] = pair else {
                return Err(Failure::Usage(format!("valeur absente : {}", pair[0])));
            };
            if !name.starts_with("--") {
                return Err(Failure::Usage(format!("option attendue : {name}")));
            }
            if options.iter().any(|(known, _)| known == name) {
                return Err(Failure::Usage(format!("option répétée : {name}")));
            }
            options.push((name.clone(), value.clone()));
        }
        Ok(Self(options))
    }

    fn take(&mut self, name: &str) -> Option<String> {
        let index = self.0.iter().position(|(known, _)| known == name)?;
        Some(self.0.swap_remove(index).1)
    }

    fn required(&mut self, name: &str) -> Result<String, Failure> {
        self.take(name)
            .ok_or_else(|| Failure::Usage(format!("option absente : {name}")))
    }

    fn path(&mut self, name: &str) -> Result<PathBuf, Failure> {
        self.required(name).map(PathBuf::from)
    }

    fn finish(self) -> Result<(), Failure> {
        match self.0.first() {
            Some((name, _)) => Err(Failure::Usage(format!("option inconnue : {name}"))),
            None => Ok(()),
        }
    }
}
