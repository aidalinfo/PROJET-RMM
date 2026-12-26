//! Outils MCP du dépannage visuel (ADR 0022, spec MCP v2 §10) : l'agent IA **propose** une
//! session sur une machine ; une fois validée dans la console par la personne pour qui il agit (et
//! acceptée sur le poste selon le mode de consentement du groupe), il voit l'écran, clique et tape
//! pendant une durée bornée.
//!
//! Chaîne de chaque appel, en plus de celle de tous les outils (organisation du jeton, accès des
//! agents IA) : portée OAuth `rmm:actions`, réglages « actions » **et** « dépannage visuel » relus en
//! base (coupé : la session ouverte de la demande se ferme), adresse du client MCP admise par la liste
//! d'IP de l'organisation ([`require_allowed_ip`], relue à chaque appel ; `desktop_session_end` en est
//! dispensé : terminer reste toujours possible), capacité `RemoteControl`, demande de la
//! personne elle-même **proposée par le même client OAuth** (contrôle commun
//! [`agent_request`] : sinon `not_found` et refus tracé, y compris d'une autre organisation),
//! session ouverte et non échue, retrouvée dans le registre pour ce même couple personne et client.
//!
//! Journal : `desktop.ai_screenshot` pour chaque capture remise (empreinte, dimensions, jamais
//! l'image) ; `desktop.ai_input` pour chaque action (action, coordonnées de la capture et de
//! l'image, touche, **texte tapé intégral**, empreinte de la capture de référence).

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use rmcp::model::JsonObject;
use rmm_protocol::desktop::{ALL_SCREENS, DesktopControl, MouseButton};
use rmm_server_auth::SCOPE_ACTIONS;
use rmm_server_core::repo::ai_actions::{
    AiActionKind, AiActionStatus, DEFAULT_SESSION_MINUTES, MAX_REASON_CHARS, MAX_SESSION_MINUTES,
    MIN_SESSION_MINUTES, NewAiDesktopRequest,
};
use rmm_server_core::{AuditEvent, MachineId, OrgScope, Outcome};
use rmm_server_relay::AiViewerError;
use rmm_server_relay::ai_viewer::frame::Snapshot;
use rmm_server_relay::ai_viewer::input::{
    Basis, InputError, Layout, MAX_KEYS_BYTES, MAX_SCROLL_NOTCHES, MAX_TYPE_CHARS, key_combo,
    mobile_key, mobile_text, type_text,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::McpCaller;
use super::tools::{Reply, Targets, ToolFailure, agent_request, agent_view, args_as, id_arg};
use crate::ai_desktop::{self, AiDesktopSession, ShotBasis};
use crate::auth::{Ctx, Need, audit_denial};
use crate::dto_ai_actions::scope_user;
use crate::routes::ai_actions::ai_action_dto;
use crate::state::ApiState;

/// Grand côté d'une capture rendue à l'agent IA, en pixels.
pub(crate) const SCREENSHOT_MAX_SIDE: u32 = 1568;
/// Délai entre une action et la capture qui en montre l'effet.
const AFTER_ACTION: Duration = Duration::from_millis(500);
/// Attente de la première image (consentement de l'utilisateur, première image clé).
const FIRST_IMAGE: Duration = Duration::from_secs(8);

/// Les outils du dépannage visuel, dans l'ordre du catalogue.
pub(crate) const DESKTOP_TOOLS: [&str; 9] = [
    "desktop_session_propose",
    "desktop_screenshot",
    "desktop_click",
    "desktop_move",
    "desktop_scroll",
    "desktop_type",
    "desktop_key",
    "desktop_select_screen",
    "desktop_session_end",
];

fn id_property() -> Value {
    json!({
        "type": "string",
        "format": "uuid",
        "description": "Identifiant de la demande de session (request_id de desktop_session_propose)"
    })
}

fn coordinate(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 0, "description": description })
}

/// Schéma d'entrée d'un outil du dépannage visuel (sans `org`, ajouté par l'appelant).
pub(crate) fn schema(name: &str) -> (Map<String, Value>, Vec<String>) {
    let mut properties = Map::new();
    let mut required = vec!["id".to_owned()];
    if name != "desktop_session_propose" {
        properties.insert("id".to_owned(), id_property());
    }
    let x = || coordinate("Abscisse dans la DERNIÈRE capture (pixels de la capture)");
    let y = || coordinate("Ordonnée dans la DERNIÈRE capture (pixels de la capture)");
    match name {
        "desktop_session_propose" => {
            required = ["machine_id", "reason"].map(str::to_owned).to_vec();
            properties.insert(
                "machine_id".to_owned(),
                json!({ "type": "string", "format": "uuid", "description": "Machine (machines_list)" }),
            );
            properties.insert(
                "duration_minutes".to_owned(),
                json!({
                    "type": "integer",
                    "minimum": MIN_SESSION_MINUTES,
                    "maximum": MAX_SESSION_MINUTES,
                    "description": format!("Durée de la session (défaut {DEFAULT_SESSION_MINUTES})")
                }),
            );
            properties.insert(
                "reason".to_owned(),
                json!({
                    "type": "string",
                    "maxLength": MAX_REASON_CHARS,
                    "description": "Ce que vous voulez voir et faire à l'écran, affiché à la \
                                    personne qui valide"
                }),
            );
        }
        "desktop_click" => {
            properties.insert("x".to_owned(), x());
            properties.insert("y".to_owned(), y());
            properties.insert(
                "button".to_owned(),
                json!({ "type": "string", "enum": ["left", "right", "middle"], "description": "left par défaut" }),
            );
            properties.insert(
                "double".to_owned(),
                json!({ "type": "boolean", "description": "Double clic" }),
            );
            required.extend(["x", "y"].map(str::to_owned));
        }
        "desktop_move" => {
            properties.insert("x".to_owned(), x());
            properties.insert("y".to_owned(), y());
            required.extend(["x", "y"].map(str::to_owned));
        }
        "desktop_scroll" => {
            properties.insert("x".to_owned(), x());
            properties.insert("y".to_owned(), y());
            properties.insert(
                "dy".to_owned(),
                json!({
                    "type": "integer",
                    "minimum": -MAX_SCROLL_NOTCHES,
                    "maximum": MAX_SCROLL_NOTCHES,
                    "description": "Crans verticaux : positif vers le bas"
                }),
            );
            properties.insert(
                "dx".to_owned(),
                json!({
                    "type": "integer",
                    "minimum": -MAX_SCROLL_NOTCHES,
                    "maximum": MAX_SCROLL_NOTCHES,
                    "description": "Crans horizontaux : positif vers la droite"
                }),
            );
            required.extend(["x", "y"].map(str::to_owned));
        }
        "desktop_type" => {
            properties.insert(
                "text".to_owned(),
                json!({
                    "type": "string",
                    "maxLength": MAX_TYPE_CHARS,
                    "description": "Texte à taper (journalisé en entier : JAMAIS de mot de passe)"
                }),
            );
            properties.insert(
                "layout".to_owned(),
                json!({
                    "type": "string",
                    "enum": ["us", "fr"],
                    "description": "Disposition du clavier DU POSTE : us (QWERTY, défaut) ou fr \
                                    (AZERTY français). Ignorée sur un téléphone Android (texte \
                                    inséré tel quel dans le champ actif). Vérifiez le résultat \
                                    sur la capture."
                }),
            );
            required.push("text".to_owned());
        }
        "desktop_key" => {
            properties.insert(
                "keys".to_owned(),
                json!({
                    "type": "string",
                    "description": "Touche ou combinaison : enter, esc, tab, win, f5, ctrl+c, \
                                    alt+f4, ctrl+shift+esc… (Ctrl+Alt+Suppr refusé). Téléphone \
                                    Android : une seule touche, esc (ou back) = Retour, home, \
                                    recents, notifications, enter, backspace, delete, tab, \
                                    flèches",
                    "maxLength": MAX_KEYS_BYTES
                }),
            );
            required.push("keys".to_owned());
        }
        "desktop_select_screen" => {
            properties.insert(
                "screen".to_owned(),
                json!({
                    "type": ["integer", "null"],
                    "minimum": 0,
                    "description": "Index de l'écran (liste `screens` de la capture), null : tous"
                }),
            );
        }
        _ => {}
    }
    (properties, required)
}

/// Arguments de `desktop_session_propose`.
#[derive(Debug, Deserialize)]
struct ProposeArgs {
    machine_id: Uuid,
    duration_minutes: Option<u32>,
    reason: String,
}

#[derive(Debug, Deserialize)]
struct PointArgs {
    x: u32,
    y: u32,
    #[serde(default)]
    button: Option<String>,
    #[serde(default)]
    double: bool,
    #[serde(default)]
    dx: Option<i32>,
    #[serde(default)]
    dy: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct TypeArgs {
    text: String,
    #[serde(default)]
    layout: Option<String>,
}

#[derive(Debug, Deserialize)]
struct KeyArgs {
    keys: String,
}

fn refused(code: &'static str, message: impl Into<String>) -> ToolFailure {
    ToolFailure::refused(code, message, None)
}

fn input_failure(error: InputError) -> ToolFailure {
    let code = match error {
        InputError::SecureAttention => "forbidden",
        InputError::Untypable(..) => "untypable",
        InputError::OutOfCapture { .. } => "out_of_capture",
        InputError::UnknownKey(_)
        | InputError::TextLength
        | InputError::KeysLength
        | InputError::MobileKey(_) => "invalid",
    };
    refused(code, error.to_string())
}

fn viewer_failure(error: AiViewerError) -> ToolFailure {
    match error {
        AiViewerError::Closed(reason) => refused(
            "session_closed",
            format!("la session de dépannage est terminée : {reason}"),
        ),
        AiViewerError::NoImage => refused(
            "no_image",
            "aucune image du poste pour l'instant (l'utilisateur n'a peut-être pas encore accepté \
             la prise en main) : réessayez dans quelques secondes",
        ),
        other => {
            tracing::warn!(error = %other, "dépannage visuel : échec du spectateur interne");
            refused("capture_failed", other.to_string())
        }
    }
}

/// Liste d'IP de l'organisation (S14, ADR 0018 révisé le 25 décembre 2026) : l'adresse du client MCP
/// doit y être admise, comme pour la console. Même règle ([`rmm_server_core::ip`]) : aucune entrée,
/// pas de restriction ; toutes expirées, refus ; liste illisible, refus (l'erreur remonte). Refus
/// audité `operator_ip.denied`, avec l'outil et le canal `mcp`.
async fn require_allowed_ip(
    state: &ApiState,
    scope: &OrgScope,
    caller: &McpCaller,
    tool: &str,
) -> Result<(), ToolFailure> {
    if state
        .db()
        .check_operator_ip(scope, caller.ip)
        .await?
        .permits()
    {
        return Ok(());
    }
    audit_denial(
        state,
        scope,
        AuditEvent::new("operator_ip.denied")
            .outcome(Outcome::Denied)
            .details(json!({ "tool": tool })),
    )
    .await;
    Err(ToolFailure::refused(
        "ip_not_allowed",
        "l'adresse IP de ce client IA n'est pas admise par la liste d'IP de l'organisation, qui \
         s'applique à la prise en main du bureau. claude.ai et ChatGPT appellent depuis les \
         serveurs de leur éditeur : un owner ou un admin peut ajouter ces plages à la liste \
         (Paramètres › Politiques de sécurité), ou la personne peut utiliser un client IA installé \
         sur un poste autorisé. L'adresse refusée figure au journal d'audit",
        Some(json!({
            "message_en": "this AI client's IP address is not allowed by the organization's IP \
                allowlist, which applies to remote desktop control. claude.ai and ChatGPT call \
                from their vendor's servers: an owner or admin can add those ranges to the list \
                (Settings › Security policies), or the person can use an AI client installed on \
                an allowed computer. The refused address is in the audit log",
        })),
    ))
}

/// Outils du dépannage visuel : portée, réglages, liste d'IP, capacité `RemoteControl`, puis l'outil.
pub(crate) async fn call(
    state: &ApiState,
    ctx: Ctx,
    caller: &McpCaller,
    console: &str,
    name: &str,
    args: &JsonObject,
) -> Result<(Reply, Targets), ToolFailure> {
    if !caller.claims.has_scope(SCOPE_ACTIONS) {
        return Err(ToolFailure::refused(
            "insufficient_scope",
            "ce client n'a pas la portée rmm:actions : la personne doit le reconnecter en \
             autorisant les actions",
            Some(json!({ "required_scope": SCOPE_ACTIONS })),
        ));
    }
    let settings = state.db().ai_access_settings(&ctx.scope).await?;
    if !settings.actions_enabled || !settings.desktop_enabled {
        let code = if settings.actions_enabled {
            "ai_desktop_disabled"
        } else {
            "ai_actions_disabled"
        };
        // Réglage coupé pendant une session : elle se ferme à cet appel au plus tard.
        if let Ok(id) = id_arg(args)
            && let Some(session) = state.ai_desktop().get_for_agent(
                ctx.scope.org_id(),
                id,
                scope_user(&ctx.scope).unwrap_or_default(),
                &caller.claims.client_id,
            )
        {
            ai_desktop::finish(state, &session, "dépannage visuel désactivé").await;
        }
        audit_denial(
            state,
            &ctx.scope,
            AuditEvent::new("mcp.denied")
                .outcome(Outcome::Denied)
                .details(json!({ "reason": code, "tool": name })),
        )
        .await;
        return Err(refused(
            code,
            "le dépannage visuel par les agents IA est désactivé pour cette organisation \
             (réglage des owner et admin dans la console)",
        ));
    }
    // Terminer ne fait que réduire l'effet : permis depuis toute adresse.
    if name != "desktop_session_end" {
        require_allowed_ip(state, &ctx.scope, caller, name).await?;
    }
    let Need(ctx, _) = Need::<crate::auth::need::RemoteControl>::checked(ctx, state).await?;
    let scope = ctx.scope.clone();
    let mut targets = Targets::new();
    if name == "desktop_session_propose" {
        return propose(state, &ctx, caller, console, args, targets).await;
    }
    let id = id_arg(args)?;
    let request = agent_request(state, &scope, caller, id, name).await?;
    targets.insert("request_id".to_owned(), json!(id));
    if let Some(machine) = request.machine_ids.first() {
        targets.insert("machine_id".to_owned(), json!(machine));
    }
    if request.kind != AiActionKind::DesktopSession {
        return Err(ToolFailure::invalid(
            "cette demande n'est pas une session de dépannage visuel",
        ));
    }
    if request.status != AiActionStatus::Approved {
        return Err(refused(
            "session_not_open",
            format!(
                "la session n'est pas ouverte (demande {}) : donnez le lien de validation à la \
                 personne et attendez qu'elle valide (action_get)",
                request.status.as_str()
            ),
        ));
    }
    let Some(session) = state.ai_desktop().get_for_agent(
        scope.org_id(),
        id,
        &request.requested_by,
        &caller.claims.client_id,
    ) else {
        return Err(refused(
            "session_closed",
            "la session de dépannage est terminée (échéance, arrêt par la personne, refus de \
             l'utilisateur du poste ou fin de la prise en main) : proposez-en une autre si besoin",
        ));
    };
    if session.expired(OffsetDateTime::now_utc()) {
        ai_desktop::finish(state, &session, "échéance de la session atteinte").await;
        return Err(refused(
            "session_expired",
            "la durée de la session est écoulée",
        ));
    }
    if let Some(reason) = session.viewer.closed() {
        ai_desktop::finish(state, &session, &reason).await;
        return Err(viewer_failure(AiViewerError::Closed(reason)));
    }
    let reply = match name {
        "desktop_screenshot" => screenshot(state, &scope, &session, None).await?,
        "desktop_session_end" => {
            ai_desktop::finish(state, &session, "fermée par l'agent IA").await;
            Reply::json(json!({
                "closed": true,
                "actions": session.actions.load(Ordering::Acquire),
            }))
        }
        _ => act(state, &scope, &session, name, args).await?,
    };
    Ok((reply, targets))
}

async fn propose(
    state: &ApiState,
    ctx: &Ctx,
    caller: &McpCaller,
    console: &str,
    args: &JsonObject,
    mut targets: Targets,
) -> Result<(Reply, Targets), ToolFailure> {
    let scope = &ctx.scope;
    let args: ProposeArgs = args_as(args)?;
    let machine = state
        .db()
        .get_machine(scope, MachineId(args.machine_id))
        .await?;
    crate::routes::machines::require_enabled(&machine)?;
    let user = scope_user(scope).unwrap_or_default();
    state
        .ai_desktop()
        .check_limits(scope.org_id(), machine.id, user)
        .map_err(|refusal| refused(refusal.code, refusal.message))?;
    let request = state
        .db()
        .create_ai_desktop_request(
            scope,
            NewAiDesktopRequest {
                client_id: caller.claims.client_id.clone(),
                reason: args.reason,
                machine: machine.id,
                duration_minutes: args.duration_minutes.unwrap_or(DEFAULT_SESSION_MINUTES),
            },
        )
        .await?;
    targets.insert("request_id".to_owned(), json!(request.id));
    targets.insert("machine_id".to_owned(), json!(machine.id));
    let dto = ai_action_dto(state, scope, request).await?;
    let mut value = agent_view(dto, console, scope)?;
    if let Value::Object(map) = &mut value {
        let id = map.get("id").cloned().unwrap_or_default();
        map.insert("request_id".to_owned(), id);
        map.insert(
            "message".to_owned(),
            json!(
                "Session en attente : vous ne voyez rien avant sa validation par la personne. \
                 Donnez-lui le lien approval_url, suivez la demande avec action_get (au plus une \
                 fois toutes les 10 secondes), puis appelez desktop_screenshot. L'utilisateur du \
                 poste peut encore devoir accepter la prise en main."
            ),
        );
    }
    Ok((Reply::json(value), targets))
}

/// Capture de l'écran rendue à l'agent IA (et retenue comme base de ses coordonnées), audit
/// `desktop.ai_screenshot`. `action` : données de l'action qui la précède, ajoutées au résultat.
async fn screenshot(
    state: &ApiState,
    scope: &OrgScope,
    session: &AiDesktopSession,
    action: Option<Value>,
) -> Result<Reply, ToolFailure> {
    let shot: Snapshot = session
        .viewer
        .screenshot(SCREENSHOT_MAX_SIDE, FIRST_IMAGE)
        .await
        .map_err(viewer_failure)?;
    *ai_desktop::lock(&session.basis) = Some(ShotBasis {
        basis: Basis {
            shot_width: shot.width,
            shot_height: shot.height,
            frame_width: shot.frame.width,
            frame_height: shot.frame.height,
        },
        screen: shot.frame.screen,
        sha256: shot.sha256.clone(),
    });
    let screen = (shot.frame.screen != ALL_SCREENS).then_some(shot.frame.screen);
    let event = AuditEvent::new("desktop.ai_screenshot")
        .target("machine", session.machine)
        .details(json!({
            "request_id": session.request_id,
            "machine_id": session.machine,
            "screen": screen,
            "width": shot.width,
            "height": shot.height,
            "frame_width": shot.frame.width,
            "frame_height": shot.frame.height,
            "sha256": shot.sha256,
        }));
    state
        .db()
        .record_audit(scope, event)
        .await
        .map_err(ToolFailure::from)?;
    let screens = session.viewer.screens();
    let mut value = json!({
        "width": shot.width,
        "height": shot.height,
        "screen": screen,
        "screens": screens.as_ref().map(|s| s.screens.iter().map(|info| json!({
            "index": info.index,
            "name": info.name,
            "width": info.width,
            "height": info.height,
            "primary": info.primary,
        })).collect::<Vec<_>>()),
        "selected_screen": screens.and_then(|s| s.selected),
        "sha256": shot.sha256,
        "consent": session.viewer.consent(),
        "session_ends_at": session.deadline.unix_timestamp(),
        "note": "Coordonnées des outils desktop_* : pixels de CETTE capture.",
    });
    if let (Some(action), Value::Object(map)) = (action, &mut value) {
        map.insert("action".to_owned(), action);
    }
    Ok(Reply {
        value,
        image: Some(shot.png),
    })
}

fn button(value: Option<&str>) -> Result<MouseButton, ToolFailure> {
    match value.unwrap_or("left") {
        "left" => Ok(MouseButton::Left),
        "right" => Ok(MouseButton::Right),
        "middle" => Ok(MouseButton::Middle),
        other => Err(ToolFailure::invalid(format!(
            "button : left, right ou middle attendu, reçu « {other} »"
        ))),
    }
}

/// Base des coordonnées : la dernière capture remise, si l'image n'a pas changé de géométrie
/// depuis (autre écran, autre résolution).
fn current_basis(session: &AiDesktopSession) -> Result<ShotBasis, ToolFailure> {
    let basis = ai_desktop::lock(&session.basis).clone().ok_or_else(|| {
        refused(
            "screenshot_required",
            "prenez d'abord une capture (desktop_screenshot) : les coordonnées sont celles de \
                 la dernière capture",
        )
    })?;
    if let Some(now) = session.viewer.geometry()
        && (now.width, now.height, now.screen)
            != (
                basis.basis.frame_width,
                basis.basis.frame_height,
                basis.screen,
            )
    {
        return Err(refused(
            "screen_changed",
            "l'image du poste a changé de dimensions ou d'écran depuis la dernière capture : \
             reprenez une capture",
        ));
    }
    Ok(basis)
}

/// Une action d'entrée : traduite, auditée, envoyée (un envoi interrompu est audité aussi), puis
/// une capture ~500 ms après.
async fn act(
    state: &ApiState,
    scope: &OrgScope,
    session: &Arc<AiDesktopSession>,
    name: &str,
    args: &JsonObject,
) -> Result<Reply, ToolFailure> {
    let mut counter = session.input.lock().await;
    let mut details = Map::new();
    let controls: Vec<DesktopControl> = match name {
        "desktop_click" | "desktop_move" | "desktop_scroll" => {
            let point: PointArgs = args_as(args)?;
            let basis = current_basis(session)?;
            let at = basis
                .basis
                .to_frame(point.x, point.y)
                .map_err(input_failure)?;
            details.insert("x".to_owned(), json!(point.x));
            details.insert("y".to_owned(), json!(point.y));
            details.insert("frame_x".to_owned(), json!(at.0));
            details.insert("frame_y".to_owned(), json!(at.1));
            details.insert("screenshot_sha256".to_owned(), json!(basis.sha256));
            match name {
                "desktop_click" => {
                    let pressed = button(point.button.as_deref())?;
                    details.insert(
                        "action".to_owned(),
                        json!(if point.double {
                            "double_click"
                        } else {
                            "click"
                        }),
                    );
                    details.insert("button".to_owned(), json!(pressed));
                    counter.click(at, pressed, point.double)
                }
                "desktop_move" => {
                    details.insert("action".to_owned(), json!("move"));
                    vec![counter.move_to(at)]
                }
                _ => {
                    let (dx, dy) = (point.dx.unwrap_or(0), point.dy.unwrap_or(0));
                    // Comparaison par intervalle : `i32::MIN.abs()` déborde (#310).
                    let notches = -MAX_SCROLL_NOTCHES..=MAX_SCROLL_NOTCHES;
                    if !notches.contains(&dx) || !notches.contains(&dy) || (dx == 0 && dy == 0) {
                        return Err(ToolFailure::invalid(format!(
                            "dx, dy : de -{MAX_SCROLL_NOTCHES} à {MAX_SCROLL_NOTCHES} crans, l'un \
                             au moins non nul"
                        )));
                    }
                    details.insert("action".to_owned(), json!("scroll"));
                    details.insert("dx".to_owned(), json!(dx));
                    details.insert("dy".to_owned(), json!(dy));
                    counter.scroll(at, dx, dy)
                }
            }
        }
        // Téléphone Android : ni clavier physique ni disposition (ADR 0020).
        "desktop_type" if session.is_android() => {
            let typed: TypeArgs = args_as(args)?;
            let chunks = mobile_text(&typed.text).map_err(input_failure)?;
            details.insert("action".to_owned(), json!("type"));
            details.insert("text".to_owned(), json!(typed.text));
            if let Some(basis) = ai_desktop::lock(&session.basis).as_ref() {
                details.insert("screenshot_sha256".to_owned(), json!(basis.sha256));
            }
            counter.type_text(chunks)
        }
        "desktop_key" if session.is_android() => {
            let key: KeyArgs = args_as(args)?;
            let mobile = mobile_key(&key.keys).map_err(input_failure)?;
            details.insert("action".to_owned(), json!("key"));
            details.insert("key".to_owned(), json!(key.keys));
            if let Some(basis) = ai_desktop::lock(&session.basis).as_ref() {
                details.insert("screenshot_sha256".to_owned(), json!(basis.sha256));
            }
            counter.mobile_key(mobile)
        }
        "desktop_type" => {
            let typed: TypeArgs = args_as(args)?;
            let layout = match typed.layout.as_deref() {
                None => Layout::Us,
                Some(value) => Layout::parse(value).ok_or_else(|| {
                    ToolFailure::invalid("layout : us (QWERTY) ou fr (AZERTY) attendu")
                })?,
            };
            let strokes = type_text(&typed.text, layout).map_err(input_failure)?;
            details.insert("action".to_owned(), json!("type"));
            details.insert("text".to_owned(), json!(typed.text));
            details.insert("layout".to_owned(), json!(layout.name()));
            if let Some(basis) = ai_desktop::lock(&session.basis).as_ref() {
                details.insert("screenshot_sha256".to_owned(), json!(basis.sha256));
            }
            counter.keys(&strokes)
        }
        "desktop_key" => {
            let key: KeyArgs = args_as(args)?;
            let strokes = key_combo(&key.keys).map_err(input_failure)?;
            details.insert("action".to_owned(), json!("key"));
            details.insert("key".to_owned(), json!(key.keys));
            if let Some(basis) = ai_desktop::lock(&session.basis).as_ref() {
                details.insert("screenshot_sha256".to_owned(), json!(basis.sha256));
            }
            counter.keys(&strokes)
        }
        "desktop_select_screen" => {
            let screen = match args.get("screen") {
                None | Some(Value::Null) => None,
                Some(value) => Some(
                    value
                        .as_u64()
                        .and_then(|index| u8::try_from(index).ok())
                        .ok_or_else(|| ToolFailure::invalid("screen : index d'écran ou null"))?,
                ),
            };
            if let (Some(index), Some(screens)) = (screen, session.viewer.screens())
                && !screens.screens.iter().any(|info| info.index == index)
            {
                return Err(ToolFailure::invalid(format!(
                    "écran {index} inconnu : voir la liste `screens` de la capture"
                )));
            }
            details.insert("action".to_owned(), json!("select_screen"));
            details.insert("screen".to_owned(), json!(screen));
            vec![
                DesktopControl::SelectScreen { screen },
                DesktopControl::RequestKeyframe,
            ]
        }
        other => {
            return Err(ToolFailure::invalid(format!("outil inconnu : {other}")));
        }
    };
    details.insert("request_id".to_owned(), json!(session.request_id));
    details.insert("machine_id".to_owned(), json!(session.machine));
    let action = Value::Object(details.clone());
    // Journal **avant** l'envoi (issue #91) : une entrée qui part vers le poste a toujours son
    // entrée d'audit. Un journal indisponible refuse l'action, rien n'est envoyé.
    let event = AuditEvent::new("desktop.ai_input")
        .target("machine", session.machine)
        .details(Value::Object(details.clone()));
    state
        .db()
        .record_audit(scope, event)
        .await
        .map_err(ToolFailure::from)?;
    let before = session.viewer.frames_applied();
    let mut sent = 0;
    if let Err(error) = session.viewer.send(&controls, &mut sent).await {
        // Envoi interrompu (session fermée en cours de séquence) : le journal dit combien
        // d'entrées sont parties.
        details.insert("controls".to_owned(), json!(controls.len()));
        details.insert("controls_sent".to_owned(), json!(sent));
        details.insert("error".to_owned(), json!(error.to_string()));
        let failed = AuditEvent::new("desktop.ai_input")
            .outcome(Outcome::Failure)
            .target("machine", session.machine)
            .details(Value::Object(details));
        if let Err(audit) = state.db().record_audit(scope, failed).await {
            tracing::error!(
                error = %audit,
                request_id = %session.request_id,
                controls_sent = sent,
                "dépannage visuel : échec de la journalisation d'un envoi interrompu"
            );
        }
        return Err(viewer_failure(error));
    }
    session.actions.fetch_add(1, Ordering::AcqRel);
    drop(counter);
    // La capture suivante montre l'effet de l'action.
    tokio::time::sleep(AFTER_ACTION).await;
    if name == "desktop_select_screen" {
        session.viewer.wait_frame_after(before, FIRST_IMAGE).await;
    }
    let mut action = action;
    if let Value::Object(map) = &mut action {
        // La capture de référence et le texte restent au journal ; l'agent sait ce qu'il a envoyé.
        map.remove("text");
        map.remove("screenshot_sha256");
    }
    match screenshot(state, scope, session, Some(action.clone())).await {
        Ok(reply) => Ok(reply),
        // L'action est partie : on le dit même sans capture.
        Err(ToolFailure::Refused {
            code: "no_image",
            message,
            ..
        }) => Ok(Reply::json(
            json!({ "action": action, "screenshot": null, "message": message }),
        )),
        Err(error) => Err(error),
    }
}
