//! GNOME sous Wayland : sessions `org.gnome.Mutter.RemoteDesktop` et `org.gnome.Mutter.ScreenCast`
//! sur le bus de session de l'utilisateur (celles qu'utilise gnome-remote-desktop ; ADR 0025, note
//! `docs/reference/wayland-gnome-kde.md`).
//!
//! Une session RemoteDesktop (injection) porte une session ScreenCast liée (`remote-desktop-session-id`)
//! qui enregistre **chaque écran** (`RecordMonitor`, pointeur incrusté) ; Mutter annonce le nœud
//! PipeWire de chaque flux (`PipeWireStreamAdded`) une fois la session démarrée. Aucun dialogue :
//! ces interfaces ne demandent rien à l'utilisateur, GNOME affiche seulement son indicateur de
//! partage d'écran dans la barre du haut. La session se ferme quand l'assistant quitte le bus.
//!
//! L'injection passe par les méthodes `Notify*` de la session : touches en codes `evdev`, pointeur
//! en coordonnées absolues **dans un flux** (l'écran qui contient le point), boutons `BTN_*`, molette
//! en crans.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::StreamExt;
use rmm_desktop::DesktopError;
use rmm_desktop::geometry::Rect;
use rmm_protocol::messages::DisplayFailure;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use super::wayland::{Opened, Output, Seat, StartFailure};

const REMOTE_DESKTOP: &str = "org.gnome.Mutter.RemoteDesktop";
const REMOTE_DESKTOP_PATH: &str = "/org/gnome/Mutter/RemoteDesktop";
const SCREEN_CAST: &str = "org.gnome.Mutter.ScreenCast";
const SCREEN_CAST_PATH: &str = "/org/gnome/Mutter/ScreenCast";
const DISPLAY_CONFIG: &str = "org.gnome.Mutter.DisplayConfig";
const DISPLAY_CONFIG_PATH: &str = "/org/gnome/Mutter/DisplayConfig";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// `cursor-mode` de `RecordMonitor` : pointeur incrusté dans l'image.
const CURSOR_EMBEDDED: u32 = 1;
/// Délai de chaque appel D-Bus.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// Échec de l'ouverture d'une session Mutter.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MutterError {
    /// Bus de session injoignable (`DBUS_SESSION_BUS_ADDRESS` absent ou périmé).
    #[error("bus de session injoignable : {0}")]
    Bus(String),
    /// Mutter absent, ou appel refusé par Mutter.
    #[error("Mutter a refusé la session : {0}")]
    Refused(String),
    /// Session verrouillée : GNOME refuse tout partage d'écran tant qu'elle l'est.
    #[error("session verrouillée : GNOME interdit le partage d'écran")]
    Locked,
    /// Réponse inattendue.
    #[error("Mutter : {0}")]
    Protocol(String),
}

impl From<MutterError> for StartFailure {
    fn from(error: MutterError) -> Self {
        let cause = match error {
            MutterError::Bus(_) | MutterError::Refused(_) => DisplayFailure::CompositorRefused,
            MutterError::Locked => DisplayFailure::SessionLocked,
            MutterError::Protocol(_) => DisplayFailure::Other,
        };
        Self {
            cause,
            detail: error.to_string(),
        }
    }
}

/// Entrées de GNOME : méthodes `Notify*` de la session.
struct MutterSeat(MutterSession);

impl Seat for MutterSeat {
    fn key(&self, evdev: u32, down: bool) -> Result<(), DesktopError> {
        self.0.key(evdev, down)
    }

    fn motion(&self, output: usize, x: f64, y: f64, _: (u32, u32)) -> Result<(), DesktopError> {
        match self.0.monitors.get(output) {
            Some(monitor) => self.0.motion(monitor, x, y),
            None => Ok(()),
        }
    }

    fn button(&self, button: u32, down: bool) -> Result<(), DesktopError> {
        let button =
            i32::try_from(button).map_err(|e| DesktopError::other("bouton", e.to_string()))?;
        self.0.button(button, down)
    }

    fn scroll(&self, vertical: bool, steps: i32) -> Result<(), DesktopError> {
        self.0.axis(if vertical { 0 } else { 1 }, steps)
    }
}

/// Ouvre la session GNOME de l'assistant : écrans enregistrés et entrées.
pub fn open_seat(patience: Duration) -> Result<Opened, StartFailure> {
    let session = MutterSession::start(patience)?;
    let outputs = session
        .monitors
        .iter()
        .map(|monitor| Output {
            name: monitor.connector.clone(),
            primary: monitor.primary,
            logical: monitor.logical,
            node: monitor.node,
        })
        .collect();
    let closed = Arc::clone(&session.closed);
    Ok(Opened {
        outputs,
        seat: Box::new(MutterSeat(session)),
        closed,
    })
}

/// Un écran enregistré.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorStream {
    /// Connecteur (`Virtual-1`, `eDP-1`…).
    pub connector: String,
    pub primary: bool,
    /// Objet D-Bus du flux (cible des mouvements absolus).
    pub stream: OwnedObjectPath,
    /// Nœud PipeWire.
    pub node: u32,
    /// Position et taille logiques dans la disposition de Mutter.
    pub logical: Rect,
}

/// `(connecteur, fabricant, produit, numéro de série)`.
type MonitorSpec = (String, String, String, String);
type Mode = (
    String,
    i32,
    i32,
    f64,
    f64,
    Vec<f64>,
    HashMap<String, OwnedValue>,
);
type PhysicalMonitor = (MonitorSpec, Vec<Mode>, HashMap<String, OwnedValue>);
type LogicalMonitor = (
    i32,
    i32,
    f64,
    u32,
    bool,
    Vec<MonitorSpec>,
    HashMap<String, OwnedValue>,
);
/// Réponse de `DisplayConfig.GetCurrentState`.
type CurrentState = (
    u32,
    Vec<PhysicalMonitor>,
    Vec<LogicalMonitor>,
    HashMap<String, OwnedValue>,
);

/// Écrans à enregistrer : connecteur du premier moniteur de chaque écran logique, principal.
pub fn monitors_to_record(logical: &[LogicalMonitor]) -> Vec<(String, bool)> {
    logical
        .iter()
        .filter_map(|(_, _, _, _, primary, monitors, _)| {
            monitors.first().map(|spec| (spec.0.clone(), *primary))
        })
        .collect()
}

/// Rectangle logique d'un flux, lu dans sa propriété `Parameters` (`position`, `size`).
pub fn stream_rect(parameters: &HashMap<String, OwnedValue>) -> Option<Rect> {
    let pair = |key: &str| -> Option<(i32, i32)> {
        let value = parameters.get(key)?;
        <(i32, i32)>::try_from(value.try_clone().ok()?).ok()
    };
    let (x, y) = pair("position").unwrap_or((0, 0));
    let (width, height) = pair("size")?;
    Some(Rect::new(
        x,
        y,
        u32::try_from(width).ok()?,
        u32::try_from(height).ok()?,
    ))
}

fn refused(error: zbus::Error) -> MutterError {
    MutterError::Refused(error.to_string())
}

fn protocol(error: impl std::fmt::Display) -> MutterError {
    MutterError::Protocol(error.to_string())
}

/// Session RemoteDesktop + ScreenCast ouverte.
pub struct MutterSession {
    runtime: tokio::runtime::Runtime,
    connection: zbus::Connection,
    session: OwnedObjectPath,
    pub monitors: Vec<MonitorStream>,
    /// Session fermée par Mutter (signal `Closed` : écran verrouillé, partage arrêté depuis
    /// l'indicateur de GNOME).
    pub closed: Arc<AtomicBool>,
}

impl MutterSession {
    /// Ouvre la session, enregistre tous les écrans et attend leurs nœuds PipeWire (au plus
    /// `patience`).
    pub fn start(patience: Duration) -> Result<Self, MutterError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("rmm-mutter")
            .enable_all()
            .build()
            .map_err(|e| MutterError::Bus(e.to_string()))?;
        let (connection, session, monitors, mut closing) = runtime.block_on(async {
            tokio::time::timeout(patience, open()).await.map_err(|_| {
                MutterError::Protocol(format!("session non démarrée en {} s", patience.as_secs()))
            })?
        })?;
        let closed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&closed);
        runtime.spawn(async move {
            if closing.next().await.is_some() {
                tracing::info!(
                    "session Mutter fermée par GNOME (verrouillage ou arrêt du partage)"
                );
                flag.store(true, Ordering::Relaxed);
            }
        });
        Ok(Self {
            runtime,
            connection,
            session,
            monitors,
            closed,
        })
    }

    fn notify(
        &self,
        method: &'static str,
        body: &(impl serde::Serialize + zbus::zvariant::DynamicType),
    ) -> Result<(), DesktopError> {
        // Sans attendre la réponse (comme gnome-remote-desktop) : un mouvement de souris ne coûte
        // pas un aller-retour sur le bus ; l'ordre des appels est celui de l'envoi.
        let message = zbus::Message::method_call(self.session.as_str(), method)
            .and_then(|builder| builder.destination(REMOTE_DESKTOP))
            .and_then(|builder| builder.interface("org.gnome.Mutter.RemoteDesktop.Session"))
            .and_then(|builder| builder.with_flags(zbus::message::Flags::NoReplyExpected))
            .and_then(|builder| builder.build(body))
            .map_err(|e| DesktopError::other(method, e.to_string()))?;
        let send = self.connection.send(&message);
        self.runtime
            .block_on(async { tokio::time::timeout(CALL_TIMEOUT, send).await })
            .map_err(|_| DesktopError::other(method, "bus de session saturé"))?
            .map_err(|e| DesktopError::other(method, e.to_string()))
    }

    /// Touche (code `evdev`) enfoncée ou relâchée.
    pub fn key(&self, evdev: u32, down: bool) -> Result<(), DesktopError> {
        self.notify("NotifyKeyboardKeycode", &(evdev, down))
    }

    /// Pointeur en `(x, y)`, en pixels **du flux** de l'écran `monitor` : Mutter les ramène lui-même
    /// à la disposition logique (division par l'échelle de l'écran quand elle s'applique).
    pub fn motion(&self, monitor: &MonitorStream, x: f64, y: f64) -> Result<(), DesktopError> {
        self.notify(
            "NotifyPointerMotionAbsolute",
            &(monitor.stream.as_str(), x, y),
        )
    }

    /// Bouton (`BTN_LEFT`…) enfoncé ou relâché.
    pub fn button(&self, button: i32, down: bool) -> Result<(), DesktopError> {
        self.notify("NotifyPointerButton", &(button, down))
    }

    /// `steps` crans de molette sur l'axe `axis` (0 vertical, 1 horizontal ; positif : vers le bas
    /// ou la droite).
    pub fn axis(&self, axis: u32, steps: i32) -> Result<(), DesktopError> {
        self.notify("NotifyPointerAxisDiscrete", &(axis, steps))
    }
}

impl Drop for MutterSession {
    fn drop(&mut self) {
        // Mutter ferme aussi la session quand l'assistant quitte le bus ; l'arrêt explicite rend
        // l'indicateur de partage aussitôt.
        if let Err(error) = self.notify("Stop", &()) {
            tracing::debug!(%error, "session Mutter déjà fermée");
        }
    }
}

async fn call<B>(
    connection: &zbus::Connection,
    destination: &str,
    path: &str,
    interface: &str,
    method: &str,
    body: &B,
) -> Result<zbus::Message, zbus::Error>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    connection
        .call_method(Some(destination), path, Some(interface), method, body)
        .await
}

/// Session ouverte : connexion, objet de la session, écrans, et abonnement à son signal `Closed`.
type OpenSession = (
    zbus::Connection,
    OwnedObjectPath,
    Vec<MonitorStream>,
    zbus::MessageStream,
);

async fn open() -> Result<OpenSession, MutterError> {
    let connection = zbus::Connection::session()
        .await
        .map_err(|e| MutterError::Bus(e.to_string()))?;

    // Écran verrouillé : gnome-shell ferme et refuse toute session de partage ; le dire plutôt
    // qu'un refus sans motif. Un économiseur absent ou muet n'empêche rien.
    match call(
        &connection,
        "org.gnome.ScreenSaver",
        "/org/gnome/ScreenSaver",
        "org.gnome.ScreenSaver",
        "GetActive",
        &(),
    )
    .await
    {
        Ok(reply) => {
            if reply.body().deserialize::<bool>().unwrap_or(false) {
                return Err(MutterError::Locked);
            }
        }
        Err(error) => tracing::debug!(%error, "état de l'économiseur d'écran inconnu"),
    }

    let state = call(
        &connection,
        DISPLAY_CONFIG,
        DISPLAY_CONFIG_PATH,
        DISPLAY_CONFIG,
        "GetCurrentState",
        &(),
    )
    .await
    .map_err(refused)?;
    let (_, _, logical, _): CurrentState = state.body().deserialize().map_err(protocol)?;
    let wanted = monitors_to_record(&logical);
    if wanted.is_empty() {
        return Err(MutterError::Protocol("aucun écran actif".into()));
    }

    let reply = call(
        &connection,
        REMOTE_DESKTOP,
        REMOTE_DESKTOP_PATH,
        REMOTE_DESKTOP,
        "CreateSession",
        &(),
    )
    .await
    .map_err(refused)?;
    let session: OwnedObjectPath = reply.body().deserialize().map_err(protocol)?;
    let reply = call(
        &connection,
        REMOTE_DESKTOP,
        session.as_str(),
        PROPERTIES,
        "Get",
        &("org.gnome.Mutter.RemoteDesktop.Session", "SessionId"),
    )
    .await
    .map_err(refused)?;
    let id: OwnedValue = reply.body().deserialize().map_err(protocol)?;
    let id = String::try_from(id).map_err(protocol)?;

    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("remote-desktop-session-id", Value::from(id.as_str()));
    let reply = call(
        &connection,
        SCREEN_CAST,
        SCREEN_CAST_PATH,
        SCREEN_CAST,
        "CreateSession",
        &(options,),
    )
    .await
    .map_err(refused)?;
    let cast: OwnedObjectPath = reply.body().deserialize().map_err(protocol)?;

    let mut streams = Vec::new();
    for (connector, primary) in wanted {
        let mut options: HashMap<&str, Value<'_>> = HashMap::new();
        options.insert("cursor-mode", Value::from(CURSOR_EMBEDDED));
        let reply = call(
            &connection,
            SCREEN_CAST,
            cast.as_str(),
            "org.gnome.Mutter.ScreenCast.Session",
            "RecordMonitor",
            &(connector.as_str(), options),
        )
        .await
        .map_err(refused)?;
        let stream: OwnedObjectPath = reply.body().deserialize().map_err(protocol)?;
        streams.push((connector, primary, stream));
    }

    // Abonnement avant le démarrage : Mutter annonce chaque nœud une seule fois.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(SCREEN_CAST)
        .map_err(protocol)?
        .interface("org.gnome.Mutter.ScreenCast.Stream")
        .map_err(protocol)?
        .member("PipeWireStreamAdded")
        .map_err(protocol)?
        .build();
    let mut added = zbus::MessageStream::for_match_rule(rule, &connection, Some(16))
        .await
        .map_err(refused)?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(REMOTE_DESKTOP)
        .map_err(protocol)?
        .path(session.as_str())
        .map_err(protocol)?
        .interface("org.gnome.Mutter.RemoteDesktop.Session")
        .map_err(protocol)?
        .member("Closed")
        .map_err(protocol)?
        .build();
    let closing = zbus::MessageStream::for_match_rule(rule, &connection, Some(4))
        .await
        .map_err(refused)?;
    call(
        &connection,
        REMOTE_DESKTOP,
        session.as_str(),
        "org.gnome.Mutter.RemoteDesktop.Session",
        "Start",
        &(),
    )
    .await
    .map_err(refused)?;

    let mut nodes: HashMap<String, u32> = HashMap::new();
    while nodes.len() < streams.len() {
        let Some(message) = added.next().await else {
            return Err(MutterError::Protocol("bus fermé avant les flux".into()));
        };
        let message = message.map_err(protocol)?;
        let header = message.header();
        let Some(path) = header.path() else { continue };
        // Signal diffusé : un autre partage d'écran (portail, gnome-remote-desktop) a les siens.
        if !streams
            .iter()
            .any(|(_, _, stream)| stream.as_str() == path.as_str())
        {
            continue;
        }
        let (node,): (u32,) = message.body().deserialize().map_err(protocol)?;
        nodes.insert(path.to_string(), node);
    }

    let mut monitors = Vec::new();
    for (connector, primary, stream) in streams {
        let reply = call(
            &connection,
            SCREEN_CAST,
            stream.as_str(),
            PROPERTIES,
            "Get",
            &("org.gnome.Mutter.ScreenCast.Stream", "Parameters"),
        )
        .await
        .map_err(refused)?;
        let value: OwnedValue = reply.body().deserialize().map_err(protocol)?;
        let parameters = HashMap::<String, OwnedValue>::try_from(value).map_err(protocol)?;
        let logical = stream_rect(&parameters)
            .ok_or_else(|| MutterError::Protocol(format!("taille du flux {connector} inconnue")))?;
        let node = nodes
            .get(stream.as_str())
            .copied()
            .ok_or_else(|| MutterError::Protocol(format!("nœud du flux {connector} inconnu")))?;
        monitors.push(MonitorStream {
            connector,
            primary,
            stream,
            node,
            logical,
        });
    }
    Ok((connection, session, monitors, closing))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(connector: &str) -> MonitorSpec {
        (connector.into(), "RHT".into(), "QEMU".into(), "0".into())
    }

    #[test]
    fn chaque_ecran_logique_est_enregistre_par_son_premier_connecteur() {
        let logical: Vec<LogicalMonitor> = vec![
            (0, 0, 1.0, 0, false, vec![spec("HDMI-1")], HashMap::new()),
            (
                1920,
                0,
                1.0,
                0,
                true,
                vec![spec("eDP-1"), spec("DP-2")],
                HashMap::new(),
            ),
            (0, 0, 1.0, 0, false, vec![], HashMap::new()),
        ];
        assert_eq!(
            monitors_to_record(&logical),
            vec![("HDMI-1".to_owned(), false), ("eDP-1".to_owned(), true)]
        );
    }

    #[test]
    fn le_rectangle_d_un_flux_vient_de_ses_parametres() {
        let mut parameters = HashMap::new();
        parameters.insert(
            "position".to_owned(),
            OwnedValue::try_from(Value::from((1280i32, 0i32))).expect("valeur"),
        );
        parameters.insert(
            "size".to_owned(),
            OwnedValue::try_from(Value::from((1024i32, 768i32))).expect("valeur"),
        );
        assert_eq!(
            stream_rect(&parameters),
            Some(Rect::new(1280, 0, 1024, 768))
        );
        parameters.remove("position");
        assert_eq!(stream_rect(&parameters), Some(Rect::new(0, 0, 1024, 768)));
        parameters.remove("size");
        assert_eq!(stream_rect(&parameters), None);
    }

    #[test]
    fn sans_bus_de_session_l_ouverture_echoue_proprement() {
        // Les runners n'ont ni bus de session ni Mutter : erreur typée, sans attente (un bus sans
        // Mutter donne `Refused`).
        let result = MutterSession::start(Duration::from_secs(5));
        assert!(result.is_err());
    }
}
