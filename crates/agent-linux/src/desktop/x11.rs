//! Capture et injection X11, en Rust pur (`x11rb`, protocole X parlé directement sur la socket,
//! sans Xlib) :
//!
//! - écrans : extension RandR (`RRGetMonitors`, version 1.5), à défaut la fenêtre racine entière ;
//! - capture : `GetImage` au format `ZPixmap` de la fenêtre racine, sur la zone choisie (pixels
//!   32 bits, ordre des octets du serveur `LSBFirst` : B, G, R, X, soit le BGRA de la chaîne de
//!   capture) ;
//! - injection : extension XTEST (`XTestFakeInput`), clavier, boutons et position absolue.
//!
//! Le processus qui appelle ce module est l'**assistant de bureau**, lancé sous le compte de
//! l'utilisateur de la console avec l'environnement de sa session (`DISPLAY`, `XAUTHORITY`) : il se
//! connecte au serveur X comme n'importe quelle application de l'utilisateur.
//!
//! Limites assumées (ADR 0010) : pas de mémoire partagée (MIT-SHM) — chaque image passe par la
//! socket ; pas de presse-papiers.

use rmm_desktop::DesktopError;
use rmm_desktop::geometry::{CaptureArea, Rect, Screen, number_screens};
use rmm_desktop::pipeline::{Captured, ScreenSource};
use rmm_desktop::pixels::Frame;
use rmm_protocol::desktop::DesktopKind;
use rmm_protocol::messages::DisplayFailure;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ConnectError;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{self, ConnectionExt as _, ImageFormat, ImageOrder};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

use super::input::InputAction;

/// `CurrentTime` du protocole X (horodatage 0 : maintenant).
const CURRENT_TIME: u32 = 0;

fn error(call: &'static str, error: impl std::fmt::Display) -> DesktopError {
    DesktopError::other(call, error.to_string())
}

/// Affichage impossible à ouvrir : cause typée (remontée au technicien dans le refus du canal) et
/// détail lisible. Le détail cite l'affichage visé et l'erreur du serveur X, jamais le cookie.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("affichage X11 indisponible : {detail}")]
pub struct DisplayUnavailable {
    pub cause: DisplayFailure,
    pub detail: String,
}

impl From<DisplayUnavailable> for DesktopError {
    fn from(failure: DisplayUnavailable) -> Self {
        DesktopError::other("connexion X11", failure.detail)
    }
}

/// Cause d'un échec de connexion au serveur X.
pub fn classify(error: &ConnectError) -> DisplayFailure {
    match error {
        ConnectError::DisplayParsingError(_) => DisplayFailure::DisplayInvalid,
        ConnectError::IoError(_) => DisplayFailure::DisplayUnreachable,
        // Réponse « Failed » ou « Authenticate » à l'établissement : le serveur refuse ce client
        // (« No protocol specified », « Authorization required… ») ; cookie absent ou refusé.
        ConnectError::SetupFailed(_) | ConnectError::SetupAuthenticate(_) => {
            DisplayFailure::AuthorizationRefused
        }
        _ => DisplayFailure::Other,
    }
}

/// Explication d'un échec de connexion : pour un refus, la raison donnée par le serveur X.
fn describe(error: &ConnectError) -> String {
    match error {
        ConnectError::SetupFailed(refused) => format!(
            "connexion refusée par le serveur X : {}",
            String::from_utf8_lossy(&refused.reason).trim()
        ),
        ConnectError::SetupAuthenticate(refused) => format!(
            "authentification exigée par le serveur X : {}",
            String::from_utf8_lossy(&refused.reason).trim()
        ),
        other => other.to_string(),
    }
}

/// Affichage visé, pour le détail d'un échec : `name`, sinon `DISPLAY`.
fn display_label(name: Option<&str>) -> String {
    match name
        .map(str::to_owned)
        .or_else(|| std::env::var("DISPLAY").ok())
    {
        Some(display) => format!("DISPLAY={display}"),
        None => "DISPLAY absent".to_owned(),
    }
}

/// Connexion au serveur X de `DISPLAY` et fenêtre racine de l'écran par défaut.
pub struct Display {
    conn: RustConnection,
    root: xproto::Window,
    root_size: (u16, u16),
}

impl Display {
    /// Se connecte au serveur X désigné par l'environnement (`DISPLAY`, `XAUTHORITY`).
    pub fn connect() -> Result<Self, DisplayUnavailable> {
        Self::connect_to(None)
    }

    /// Se connecte au serveur X `name` (`:0`…), ou à celui de `DISPLAY`.
    pub fn connect_to(name: Option<&str>) -> Result<Self, DisplayUnavailable> {
        let unavailable = |cause, message: &dyn std::fmt::Display| DisplayUnavailable {
            cause,
            detail: format!("{} : {message}", display_label(name)),
        };
        let (conn, screen) =
            x11rb::connect(name).map_err(|e| unavailable(classify(&e), &describe(&e)))?;
        let setup = conn.setup();
        let root_screen = setup
            .roots
            .get(screen)
            .ok_or_else(|| unavailable(DisplayFailure::Other, &"écran par défaut absent"))?;
        let root = root_screen.root;
        let root_size = (root_screen.width_in_pixels, root_screen.height_in_pixels);
        let depth = root_screen.root_depth;
        let bits = setup
            .pixmap_formats
            .iter()
            .find(|format| format.depth == depth)
            .map(|format| format.bits_per_pixel);
        check_format(setup.image_byte_order == ImageOrder::LSB_FIRST, depth, bits)
            .map_err(|e| unavailable(DisplayFailure::UnsupportedFormat, &e.message))?;
        Ok(Self {
            conn,
            root,
            root_size,
        })
    }

    /// Vrai si le serveur a l'extension XTEST (injection).
    pub fn has_xtest(&self) -> bool {
        matches!(
            self.conn
                .extension_information(x11rb::protocol::xtest::X11_EXTENSION_NAME),
            Ok(Some(_))
        )
    }

    /// Écrans (moniteurs RandR) ; la fenêtre racine entière à défaut.
    pub fn screens(&self) -> Result<Vec<Screen>, DesktopError> {
        let monitors = self.monitors().unwrap_or_else(|failure| {
            tracing::debug!(%failure, "moniteurs RandR illisibles : écran unique");
            Vec::new()
        });
        Ok(screens_from(monitors, self.root_size))
    }

    fn monitors(&self) -> Result<Vec<Monitor>, DesktopError> {
        self.conn
            .randr_query_version(1, 5)
            .map_err(|e| error("RRQueryVersion", e))?
            .reply()
            .map_err(|e| error("RRQueryVersion", e))?;
        let reply = self
            .conn
            .randr_get_monitors(self.root, true)
            .map_err(|e| error("RRGetMonitors", e))?
            .reply()
            .map_err(|e| error("RRGetMonitors", e))?;
        let mut monitors = Vec::with_capacity(reply.monitors.len());
        for monitor in reply.monitors {
            let name = self
                .conn
                .get_atom_name(monitor.name)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .map(|reply| String::from_utf8_lossy(&reply.name).into_owned())
                .unwrap_or_default();
            monitors.push(Monitor {
                name,
                primary: monitor.primary,
                rect: Rect::new(
                    i32::from(monitor.x),
                    i32::from(monitor.y),
                    u32::from(monitor.width),
                    u32::from(monitor.height),
                ),
            });
        }
        Ok(monitors)
    }

    /// Copie le rectangle `(x, y, width, height)` de l'écran, en BGRA, dans `frame` (déjà à cette
    /// taille).
    pub fn grab(&self, x: i32, y: i32, frame: &mut Frame) -> Result<(), DesktopError> {
        let to_i16 = |v: i32| i16::try_from(v).map_err(|_| error("GetImage", "hors du repère"));
        let to_u16 = |v: u32| u16::try_from(v).map_err(|_| error("GetImage", "zone trop grande"));
        let reply = self
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                to_i16(x)?,
                to_i16(y)?,
                to_u16(frame.width)?,
                to_u16(frame.height)?,
                u32::MAX,
            )
            .map_err(|e| error("GetImage", e))?
            .reply()
            .map_err(|e| error("GetImage", e))?;
        let stride = frame.stride();
        if reply.data.len() < stride * frame.height as usize {
            return Err(error("GetImage", "image tronquée"));
        }
        frame.blit(0, 0, &reply.data, stride, frame.width, frame.height);
        Ok(())
    }

    /// Position du pointeur dans la fenêtre racine (diagnostic et tests réels).
    pub fn pointer(&self) -> Result<(i16, i16), DesktopError> {
        let reply = self
            .conn
            .query_pointer(self.root)
            .map_err(|e| error("QueryPointer", e))?
            .reply()
            .map_err(|e| error("QueryPointer", e))?;
        Ok((reply.root_x, reply.root_y))
    }

    /// Injecte `actions` (XTEST) ; une action refusée par le serveur est rapportée.
    pub fn inject(&self, actions: &[InputAction]) -> Result<(), DesktopError> {
        for action in actions {
            let (kind, detail, x, y) = match *action {
                InputAction::Key { keycode, down } => {
                    let kind = if down {
                        xproto::KEY_PRESS_EVENT
                    } else {
                        xproto::KEY_RELEASE_EVENT
                    };
                    (kind, keycode, 0, 0)
                }
                InputAction::Button { button, down } => {
                    let kind = if down {
                        xproto::BUTTON_PRESS_EVENT
                    } else {
                        xproto::BUTTON_RELEASE_EVENT
                    };
                    (kind, button, 0, 0)
                }
                // `detail` 0 : position absolue dans la fenêtre racine.
                InputAction::Move { x, y } => (xproto::MOTION_NOTIFY_EVENT, 0, x, y),
            };
            self.conn
                .xtest_fake_input(kind, detail, CURRENT_TIME, self.root, x, y, 0)
                .map_err(|e| error("XTestFakeInput", e))?;
        }
        self.conn.flush().map_err(|e| error("XTestFakeInput", e))
    }
}

/// Le serveur doit donner des pixels de 32 bits dans l'ordre B, G, R, X (profondeur 24 ou 32,
/// octets de poids faible d'abord) : c'est le cas de tous les serveurs X des distributions
/// supportées sur x86_64 et aarch64.
pub fn check_format(
    lsb_first: bool,
    depth: u8,
    bits_per_pixel: Option<u8>,
) -> Result<(), DesktopError> {
    if lsb_first && matches!(depth, 24 | 32) && bits_per_pixel == Some(32) {
        Ok(())
    } else {
        Err(DesktopError::other(
            "format d'image X11",
            format!(
                "non pris en charge (profondeur {depth}, {} bits par pixel, {})",
                bits_per_pixel.map_or_else(|| "?".to_owned(), |bits| bits.to_string()),
                if lsb_first { "LSBFirst" } else { "MSBFirst" }
            ),
        ))
    }
}

/// Un moniteur RandR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub primary: bool,
    pub rect: Rect,
}

/// Écrans numérotés à partir des moniteurs ; sans moniteur utilisable, la fenêtre racine.
pub fn screens_from(monitors: Vec<Monitor>, root: (u16, u16)) -> Vec<Screen> {
    let mut screens: Vec<Screen> = monitors
        .into_iter()
        .filter(|monitor| !monitor.rect.is_empty())
        .map(|monitor| Screen {
            index: 0,
            name: if monitor.name.is_empty() {
                "X11".to_owned()
            } else {
                monitor.name
            },
            rect: monitor.rect,
            primary: monitor.primary,
        })
        .collect();
    if screens.is_empty() {
        screens.push(Screen {
            index: 0,
            name: "X11".to_owned(),
            rect: Rect::new(0, 0, u32::from(root.0), u32::from(root.1)),
            primary: true,
        });
    }
    if !screens.iter().any(|screen| screen.primary) {
        screens[0].primary = true;
    }
    number_screens(screens)
}

/// Source d'images X11 pour la chaîne de capture.
pub struct X11Source {
    display: Display,
    previous: Vec<u8>,
}

impl X11Source {
    pub fn new(display: Display) -> Self {
        Self {
            display,
            previous: Vec::new(),
        }
    }
}

impl ScreenSource for X11Source {
    fn screens(&mut self) -> Result<Vec<Screen>, DesktopError> {
        self.display.screens()
    }

    fn capture(&mut self, area: &CaptureArea, frame: &mut Frame) -> Result<Captured, DesktopError> {
        self.display.grab(area.rect.x, area.rect.y, frame)?;
        if frame.data == self.previous {
            return Ok(Captured::Unchanged);
        }
        self.previous.clone_from(&frame.data);
        Ok(Captured::New)
    }

    fn desktop(&mut self) -> DesktopKind {
        DesktopKind::Default
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_serveur_x_injoignable_donne_une_erreur_de_connexion() {
        // Aucun serveur sur l'affichage 4242 : erreur explicite, jamais un écran vide.
        let Err(failure) = Display::connect_to(Some(":4242")) else {
            panic!("connexion inattendue à :4242");
        };
        assert_eq!(
            failure.cause,
            DisplayFailure::DisplayUnreachable,
            "{failure}"
        );
        assert!(failure.detail.starts_with("DISPLAY=:4242 : "), "{failure}");
        assert!(
            DesktopError::from(failure)
                .to_string()
                .contains("connexion X11")
        );
    }

    #[test]
    fn un_display_illisible_est_nomme() {
        let Err(failure) = Display::connect_to(Some("pas un affichage")) else {
            panic!("connexion inattendue");
        };
        assert_eq!(failure.cause, DisplayFailure::DisplayInvalid, "{failure}");
        assert!(
            failure.detail.starts_with("DISPLAY=pas un affichage : "),
            "{failure}"
        );
    }

    /// Faux serveur X sur 127.0.0.1 (port 6000 + n) qui refuse l'établissement comme un vrai serveur
    /// sans cookie valable : réponse « Failed » avec la raison `reason`. Rend le nom d'affichage.
    fn refusing_x_server(reason: &'static [u8]) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        let (listener, display) = (40..400)
            .find_map(|n| {
                std::net::TcpListener::bind(("127.0.0.1", 6000 + n))
                    .ok()
                    .map(|listener| (listener, n))
            })
            .expect("port libre pour le faux serveur X");
        let server = std::thread::spawn(move || {
            let (mut client, _) = listener.accept().expect("client X");
            // Demande d'établissement : ordre des octets, version, longueurs du nom et du cookie.
            let mut head = [0u8; 12];
            client.read_exact(&mut head).expect("en-tête du client");
            let little = head[0] == b'l';
            let u16_at = |i: usize| {
                let bytes = [head[i], head[i + 1]];
                if little {
                    u16::from_le_bytes(bytes)
                } else {
                    u16::from_be_bytes(bytes)
                }
            };
            let pad = |n: usize| n.div_ceil(4) * 4;
            let mut auth = vec![0u8; pad(usize::from(u16_at(6))) + pad(usize::from(u16_at(8)))];
            client
                .read_exact(&mut auth)
                .expect("autorisation du client");
            let put = |v: u16| {
                if little {
                    v.to_le_bytes()
                } else {
                    v.to_be_bytes()
                }
            };
            let padded = pad(reason.len());
            let mut reply = vec![0u8, u8::try_from(reason.len()).expect("raison courte")];
            reply.extend_from_slice(&put(11));
            reply.extend_from_slice(&put(0));
            reply.extend_from_slice(&put(u16::try_from(padded / 4).expect("longueur")));
            reply.extend_from_slice(reason);
            reply.resize(8 + padded, 0);
            client.write_all(&reply).expect("réponse");
        });
        (format!("127.0.0.1:{display}"), server)
    }

    #[test]
    fn un_serveur_x_qui_refuse_le_client_donne_une_autorisation_refusee() {
        let (display, server) = refusing_x_server(b"No protocol specified");
        let Err(failure) = Display::connect_to(Some(&display)) else {
            panic!("connexion acceptée par un serveur qui refuse");
        };
        server.join().expect("faux serveur X");
        assert_eq!(
            failure.cause,
            DisplayFailure::AuthorizationRefused,
            "{failure}"
        );
        assert!(
            failure.detail.starts_with(&format!("DISPLAY={display} : ")),
            "{failure}"
        );
        assert!(
            failure.detail.contains("No protocol specified"),
            "{failure}"
        );
    }

    #[test]
    fn seul_le_format_bgrx_32_bits_est_accepte() {
        assert!(check_format(true, 24, Some(32)).is_ok());
        assert!(check_format(true, 32, Some(32)).is_ok());
        assert!(check_format(false, 24, Some(32)).is_err());
        assert!(check_format(true, 16, Some(16)).is_err());
        assert!(check_format(true, 24, Some(24)).is_err());
        let refused = check_format(true, 24, None).expect_err("format inconnu");
        assert!(refused.to_string().contains("non pris en charge"));
    }

    #[test]
    fn les_moniteurs_deviennent_des_ecrans_numerotes() {
        let screens = screens_from(
            vec![
                Monitor {
                    name: "DP-1".into(),
                    primary: false,
                    rect: Rect::new(1920, 0, 1280, 1024),
                },
                Monitor {
                    name: "HDMI-1".into(),
                    primary: true,
                    rect: Rect::new(0, 0, 1920, 1080),
                },
                Monitor {
                    name: "vide".into(),
                    primary: false,
                    rect: Rect::new(0, 0, 0, 0),
                },
            ],
            (3200, 1080),
        );
        assert_eq!(screens.len(), 2);
        assert_eq!((screens[0].index, screens[0].name.as_str()), (0, "HDMI-1"));
        assert!(screens[0].primary);
        assert_eq!((screens[1].index, screens[1].name.as_str()), (1, "DP-1"));
    }

    #[test]
    fn sans_moniteur_la_fenetre_racine_est_l_ecran_principal() {
        let screens = screens_from(Vec::new(), (1024, 768));
        assert_eq!(screens.len(), 1);
        assert_eq!(screens[0].rect, Rect::new(0, 0, 1024, 768));
        assert!(screens[0].primary);
        // Moniteurs sans principal déclaré : le premier le devient.
        let screens = screens_from(
            vec![Monitor {
                name: String::new(),
                primary: false,
                rect: Rect::new(0, 0, 800, 600),
            }],
            (800, 600),
        );
        assert!(screens[0].primary);
        assert_eq!(screens[0].name, "X11");
    }
}
