//! Sessions de dépannage visuel des agents IA (ADR 0022, spec MCP v2 §10).
//!
//! Une session naît **seulement** de la validation d'une demande `desktop_session` dans la console
//! (`POST /ai-actions/{id}/approve`, jeton de session, connexion récente). Elle ouvre (ou, dans une
//! course, rejoint) la session de bureau du relais avec le consentement du groupe de la machine,
//! puis y attache un spectateur interne ([`rmm_server_relay::AiViewer`]) que pilotent les outils
//! MCP `desktop_*`.
//!
//! Bornes : une session d'agent IA par machine, trois par personne (vérifiées sous un même verrou à
//! l'ouverture), durée de 5 à 30 minutes. Fin : échéance, `desktop_session_end`, arrêt par une
//! personne (`POST /ai-actions/{id}/stop`), réglage coupé, refus de consentement ou fin de la session
//! du relais. Chaque fin est enregistrée (`session_closed_at`) et auditée
//! (`desktop.ai_session.close`, motif, durée, nombre d'actions).
//!
//! Registre en mémoire : une seule instance de rmm-server (N4). Après un redémarrage, les sessions
//! en cours sont perdues ; le planificateur clôt leur demande à l'échéance.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rmm_protocol::handshake::OsFamily;
use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::{ChannelKind, ChannelParams, DesktopParams};
use rmm_server_core::repo::ai_actions::AiActionRequest;
use rmm_server_core::repo::machines::Machine;
use rmm_server_core::{AuditEvent, MachineId, OrgId, OrgScope, Outcome};
use rmm_server_relay::ai_viewer::input::{Basis, InputCounter};
use rmm_server_relay::authority::CancellationToken;
use rmm_server_relay::{AiViewer, Opened};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::auth::Ctx;
use crate::dto_ai_actions::scope_user;
use crate::error::ApiError;
use crate::routes::desktop::{consent_for_agent, desktop_consent};
use crate::routes::terminal::relay_error;
use crate::state::ApiState;

/// Sessions d'agent IA par personne et par organisation, au plus.
pub(crate) const MAX_SESSIONS_PER_USER: usize = 3;

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ouverture refusée : code et message lisible (rendus à la console et à l'agent IA).
#[derive(Debug)]
pub(crate) struct OpenRefusal {
    pub code: &'static str,
    pub message: String,
}

impl OpenRefusal {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Issue #49 : tant qu'un agent IA tient le clavier et la souris d'un poste pour une personne, la
/// console de cette personne n'agit pas sur le parc. Le serveur ne sait pas reconnaître le poste
/// d'où la console est utilisée : si c'est celui que pilote l'agent, il pourrait valider ses propres
/// demandes ou lancer une exécution depuis l'écran. Refus `409 ai_session_open`, dans toutes les
/// organisations de la personne ; elle arrête la session puis agit. Chaque refus est audité
/// ([`audit_refusal`]).
///
/// `watched` : la machine d'une prise en main demandée. Celle d'une session de l'agent reste
/// permise (la personne y regarde ce que fait l'agent ; l'agent tient déjà ce poste).
pub(crate) async fn refuse_while_ai_session(
    state: &ApiState,
    ctx: &Ctx,
    watched: Option<MachineId>,
) -> Result<(), ApiError> {
    let Some(user) = scope_user(&ctx.scope) else {
        return Ok(());
    };
    let live = state
        .ai_desktop()
        .live_for_user(user, OffsetDateTime::now_utc());
    if live.is_empty() {
        return Ok(());
    }
    if let Some(machine) = watched
        && live
            .iter()
            .any(|(org, on)| org == ctx.scope.org_id() && *on == machine)
    {
        return Ok(());
    }
    audit_refusal(state, ctx, None).await;
    Err(ai_session_open())
}

fn ai_session_open() -> ApiError {
    ApiError::new(
        axum::http::StatusCode::CONFLICT,
        "ai_session_open",
        "une session de dépannage visuel d'un agent IA est ouverte pour vous : arrêtez-la avant \
         d'agir depuis la console (l'agent tient le clavier et la souris d'un poste, peut-être \
         celui-ci)",
    )
}

/// Action d'audit d'une requête de la console refusée pendant une session d'agent IA de la
/// personne : la même que celle de la console Nuxt pour ses routes Better Auth ; `details.path`
/// dit d'où vient le refus (`/api/v1/…` ici).
const AI_SESSION_REFUSAL_ACTION: &str = "auth.ai_session.denied";

/// Inscrit un refus `409 ai_session_open` (issue #49) au journal de l'organisation **de la
/// requête** (C5) : acteur, adresse source, résultat `denied`, méthode et gabarit de chemin. Rien
/// de la session de l'agent (organisation, machine) : elle peut être dans une autre organisation.
///
/// Une entrée par refus, sans la borne des refus d'autorisation (#31) : décision du commanditaire.
/// Aucun autre audit ne suit le refus (il précède l'exigence de capacité et l'action). Sans route
/// HTTP (appel du serveur MCP), rien : `mcp.tool_call` inscrit déjà le statut de l'appel. Un échec
/// d'écriture est journalisé, et la requête reste refusée.
async fn audit_refusal(state: &ApiState, ctx: &Ctx, session: Option<SessionId>) {
    let Some(route) = &ctx.route else {
        return;
    };
    let mut event = AuditEvent::new(AI_SESSION_REFUSAL_ACTION)
        .outcome(Outcome::Denied)
        .details(json!({ "method": route.method, "path": route.path }));
    if let Some(session) = session {
        event = event.target("relay_session", session);
    }
    if let Err(error) = state.db().record_audit(&ctx.scope, event).await {
        tracing::error!(
            ?error,
            "refus ai_session_open non inscrit au journal d'audit"
        );
    }
}

/// Issue #49 (contre-revue `081226`) : une jambe de navigateur (terminal, bureau, fichiers) de la
/// personne n'est permise pendant ses sessions d'agent IA que si c'est la **vue du bureau** d'une
/// machine que tient l'un de ses agents (elle y regarde ce que fait l'agent). Un terminal, même
/// sur cette machine, donnerait à l'agent un shell SYSTEM ; une jambe sur un autre poste, un poste
/// de plus.
pub(crate) fn leg_permitted(
    live: &[(OrgId, MachineId)],
    org: &OrgId,
    kind: ChannelKind,
    machine: MachineId,
) -> bool {
    live.is_empty()
        || (kind == ChannelKind::Desktop
            && live
                .iter()
                .any(|(on_org, on)| on_org == org && *on == machine))
}

/// Ouverture d'une jambe de navigateur ([`crate::routes::terminal::serve_viewer`]) sur la session
/// `session` du relais : refusée (`409 ai_session_open`, audité) pendant une session d'agent IA de
/// la personne, sauf [`leg_permitted`]. Appelée **après** l'inscription de la jambe au registre :
/// une session qui s'ouvre entre les deux la coupe ([`AiDesktopSessions::cut_legs`]).
pub(crate) async fn refuse_leg_while_ai_session(
    state: &ApiState,
    ctx: &Ctx,
    session: SessionId,
    kind: ChannelKind,
    machine: MachineId,
) -> Result<(), ApiError> {
    let Some(user) = scope_user(&ctx.scope) else {
        return Ok(());
    };
    let live = state
        .ai_desktop()
        .live_for_user(user, OffsetDateTime::now_utc());
    if leg_permitted(&live, ctx.scope.org_id(), kind, machine) {
        return Ok(());
    }
    // La session du relais a été trouvée dans l'organisation de la requête : cible du refus.
    audit_refusal(state, ctx, Some(session)).await;
    Err(ai_session_open())
}

/// Jambe d'un navigateur en cours, que l'ouverture d'une session d'agent IA de la personne coupe.
struct BrowserLeg {
    user: String,
    org: OrgId,
    kind: ChannelKind,
    machine: MachineId,
    revoked: CancellationToken,
}

/// Routes de la console, autres que des lectures, qui restent permises pendant une session de
/// dépannage visuel de la personne (issue #49, garde par défaut de [`refuse_console_write`]).
/// Gabarits de chemin tels que les déclare le routeur, sans le préfixe `/api/v1`.
const PERMITTED_DURING_AI_SESSION: &[(&str, &str)] = &[
    // Arrêter, refuser, annuler : jamais empêché.
    ("POST", "/ai-actions/{id}/refuse"),
    ("POST", "/ai-actions/{id}/stop"),
    ("POST", "/executions/{id}/cancel"),
    ("POST", "/deployments/{id}/cancel"),
    ("POST", "/agent-update-campaigns/{id}/cancel"),
    // Le gestionnaire applique lui-même [`refuse_while_ai_session`] : après la lecture de la
    // demande (une demande d'une autre organisation reste introuvable, C3), ou avec la machine
    // regardée (la personne peut rejoindre la session de l'agent sur son poste).
    ("POST", "/ai-actions/{id}/approve"),
    ("POST", "/machines/{id}/desktop-sessions"),
];

/// Issue #49, garde par défaut : pendant une session de dépannage visuel d'un agent IA pour la
/// personne, toute requête de sa console autre qu'une lecture (`GET`, `HEAD`) est refusée
/// (`409 ai_session_open`), sauf les routes de [`PERMITTED_DURING_AI_SESSION`]. Appelée par
/// l'extracteur [`crate::auth::Need`] : une route nouvelle est refusée sans rien ajouter. Les
/// outils MCP n'y passent pas (ils obtiennent leur `Need` par `Need::checked`).
pub(crate) async fn refuse_console_write(
    parts: &axum::http::request::Parts,
    state: &ApiState,
    ctx: &Ctx,
) -> Result<(), ApiError> {
    if parts.method.is_safe() {
        return Ok(());
    }
    let method = parts.method.as_str();
    let permitted = parts
        .extensions
        .get::<axum::extract::MatchedPath>()
        .is_some_and(|matched| {
            let template = matched.as_str();
            PERMITTED_DURING_AI_SESSION
                .iter()
                .any(|(m, path)| *m == method && template.ends_with(path))
        });
    if permitted {
        return Ok(());
    }
    refuse_while_ai_session(state, ctx, None).await
}

/// Capture sur laquelle l'agent IA s'est fondé (traduction de ses coordonnées, audit).
#[derive(Debug, Clone)]
pub(crate) struct ShotBasis {
    pub basis: Basis,
    /// Écran affiché dans l'image d'origine.
    pub screen: u8,
    pub sha256: String,
}

/// Une session de dépannage visuel ouverte.
pub(crate) struct AiDesktopSession {
    pub request_id: Uuid,
    pub org: OrgId,
    pub machine: MachineId,
    /// Système de la machine à l'ouverture : un téléphone Android reçoit texte et touches sous
    /// leur forme mobile.
    pub os_family: Option<OsFamily>,
    pub requested_by: String,
    /// Client OAuth qui a proposé la demande : seul l'agent IA de ce client pilote la session
    /// (issue #66).
    pub client_id: String,
    /// Portée de la personne, canal `mcp` du client de la demande : ouverture, fin et entrées du
    /// relais sont journalisées à son nom, avec `via: "mcp"`.
    pub scope: OrgScope,
    pub deadline: OffsetDateTime,
    pub viewer: AiViewer,
    /// La session du relais a été ouverte pour l'agent IA (et non rejointe) : sa fin la termine.
    opened: bool,
    pub actions: AtomicU32,
    pub basis: Mutex<Option<ShotBasis>>,
    /// Les actions d'une session passent une à une (numéros, capture qui suit).
    pub input: tokio::sync::Mutex<InputCounter>,
    finished: AtomicBool,
}

impl AiDesktopSession {
    pub(crate) fn session_id(&self) -> SessionId {
        self.viewer.session_id()
    }

    pub(crate) fn expired(&self, now: OffsetDateTime) -> bool {
        now >= self.deadline
    }

    pub(crate) fn is_android(&self) -> bool {
        self.os_family == Some(OsFamily::Android)
    }
}

/// Registre des sessions ouvertes, clé : la demande.
#[derive(Default)]
pub(crate) struct AiDesktopSessions {
    sessions: Mutex<HashMap<Uuid, Arc<AiDesktopSession>>>,
    /// Jambes des navigateurs en cours (issue #49), clé : numéro d'inscription.
    legs: Mutex<HashMap<u64, BrowserLeg>>,
    next_leg: AtomicU64,
    /// Les ouvertures passent une à une : les bornes tiennent sous la concurrence.
    opening: tokio::sync::Mutex<()>,
}

impl AiDesktopSessions {
    /// Inscrit la jambe d'un navigateur ; rend son numéro, à retirer à sa fin.
    pub(crate) fn register_leg(
        &self,
        user: String,
        org: OrgId,
        kind: ChannelKind,
        machine: MachineId,
        revoked: CancellationToken,
    ) -> u64 {
        let id = self.next_leg.fetch_add(1, Ordering::Relaxed);
        lock(&self.legs).insert(
            id,
            BrowserLeg {
                user,
                org,
                kind,
                machine,
                revoked,
            },
        );
        id
    }

    pub(crate) fn unregister_leg(&self, id: u64) {
        lock(&self.legs).remove(&id);
    }

    /// Coupe les jambes de navigateur de `user` que ses sessions d'agent IA en cours ne permettent
    /// pas ([`leg_permitted`]). Rend le nombre de jambes coupées.
    pub(crate) fn cut_legs(&self, user: &str, now: OffsetDateTime) -> usize {
        let live = self.live_for_user(user, now);
        self.cut_legs_with(user, &live)
    }

    /// [`Self::cut_legs`] avec les sessions en cours `live` de la personne.
    fn cut_legs_with(&self, user: &str, live: &[(OrgId, MachineId)]) -> usize {
        let legs = lock(&self.legs);
        let mut cut = 0;
        for leg in legs.values() {
            if leg.user == user
                && !leg.revoked.is_cancelled()
                && !leg_permitted(live, &leg.org, leg.kind, leg.machine)
            {
                leg.revoked.cancel();
                cut += 1;
            }
        }
        cut
    }

    /// Session ouverte d'une demande de l'organisation `org`.
    pub(crate) fn get(&self, org: &OrgId, request: Uuid) -> Option<Arc<AiDesktopSession>> {
        lock(&self.sessions)
            .get(&request)
            .filter(|session| session.org == *org)
            .cloned()
    }

    /// Session ouverte d'une demande, **pour l'agent IA** qui l'a proposée : la personne `user` et
    /// le client OAuth `client_id` (issue #66). La console passe par [`Self::get`] : la personne y
    /// garde l'arrêt quel que soit le client.
    pub(crate) fn get_for_agent(
        &self,
        org: &OrgId,
        request: Uuid,
        user: &str,
        client_id: &str,
    ) -> Option<Arc<AiDesktopSession>> {
        self.get(org, request)
            .filter(|session| session.requested_by == user && session.client_id == client_id)
    }

    /// Une session d'agent IA est-elle ouverte sur la machine ?
    pub(crate) fn busy_machine(&self, org: &OrgId, machine: MachineId) -> bool {
        lock(&self.sessions)
            .values()
            .any(|session| session.org == *org && session.machine == machine)
    }

    /// Sessions en cours pour la personne, **toutes organisations confondues** : son
    /// organisation et sa machine. Une session échue n'en est plus une.
    pub(crate) fn live_for_user(&self, user: &str, now: OffsetDateTime) -> Vec<(OrgId, MachineId)> {
        lock(&self.sessions)
            .values()
            .filter(|session| session.requested_by == user && !session.expired(now))
            .map(|session| (session.org.clone(), session.machine))
            .collect()
    }

    /// Sessions ouvertes pour la personne dans l'organisation.
    pub(crate) fn count_for(&self, org: &OrgId, user: &str) -> usize {
        lock(&self.sessions)
            .values()
            .filter(|session| session.org == *org && session.requested_by == user)
            .count()
    }

    /// Bornes d'une nouvelle session : une par machine, trois par personne.
    pub(crate) fn check_limits(
        &self,
        org: &OrgId,
        machine: MachineId,
        user: &str,
    ) -> Result<(), OpenRefusal> {
        if self.busy_machine(org, machine) {
            return Err(OpenRefusal::new(
                "desktop_busy",
                "un agent IA a déjà une session de dépannage ouverte sur cette machine",
            ));
        }
        if self.count_for(org, user) >= MAX_SESSIONS_PER_USER {
            return Err(OpenRefusal::new(
                "too_many_sessions",
                format!(
                    "{MAX_SESSIONS_PER_USER} sessions de dépannage d'agent IA déjà ouvertes pour \
                     cette personne : fermez-en une"
                ),
            ));
        }
        Ok(())
    }

    fn sessions_of(&self, org: &OrgId) -> Vec<Arc<AiDesktopSession>> {
        lock(&self.sessions)
            .values()
            .filter(|session| session.org == *org)
            .cloned()
            .collect()
    }
}

/// Nom présenté à l'utilisateur du poste dans le dialogue de consentement : un agent IA, et la
/// personne pour qui il agit (l'agent du poste en garde 80 caractères).
pub(crate) fn consent_name(email: &str) -> String {
    format!("Agent IA / AI agent ({email})")
}

/// Ouvre la session d'une demande `desktop_session` réservée : session de bureau du relais
/// (consentement du groupe), spectateur interne, registre, surveillance de l'échéance. Audit
/// `desktop.ai_session.open` au nom de `scope` (la personne, canal `mcp`).
pub(crate) async fn open(
    state: &ApiState,
    scope: OrgScope,
    request: &AiActionRequest,
    machine: &Machine,
    email: &str,
) -> Result<SessionId, OpenRefusal> {
    let registry = state.ai_desktop();
    let _opening = registry.opening.lock().await;
    registry.check_limits(scope.org_id(), machine.id, &request.requested_by)?;
    let group = state
        .db()
        .get_group(&scope, machine.group_id)
        .await
        .map_err(|error| OpenRefusal::new("open_failed", error.to_string()))?;
    let params = ChannelParams::Desktop(DesktopParams {
        consent: consent_for_agent(desktop_consent(machine.os_family, group.consent_mode)),
        operator_name: consent_name(email),
        view_only: false,
    });
    let opened = state
        .relay()
        .open_or_join_session(&scope, machine.id, machine.agent_id, params)
        .await
        .map_err(|error| {
            let api = relay_error(error);
            OpenRefusal::new(api.code(), api.message().to_owned())
        })?;
    let (grant, new) = match opened {
        Opened::New(grant) => (grant, true),
        Opened::Joined(grant) => (grant, false),
    };
    let viewer = state
        .relay()
        .attach_ai_viewer(scope.clone(), grant.session_id)
        .map_err(|error| OpenRefusal::new("open_failed", error.to_string()))?;
    let minutes = i64::from(request.duration_minutes.unwrap_or(15));
    let session = Arc::new(AiDesktopSession {
        request_id: request.id,
        org: scope.org_id().clone(),
        machine: machine.id,
        os_family: machine.os_family,
        requested_by: request.requested_by.clone(),
        client_id: request.client_id.clone(),
        scope: scope.clone(),
        deadline: OffsetDateTime::now_utc() + time::Duration::minutes(minutes),
        viewer,
        opened: new,
        actions: AtomicU32::new(0),
        basis: Mutex::new(None),
        input: tokio::sync::Mutex::new(InputCounter::default()),
        finished: AtomicBool::new(false),
    });
    lock(&registry.sessions).insert(request.id, Arc::clone(&session));
    // Issue #49 : ce que la personne avait ouvert avant (terminal, prise en main d'un autre poste,
    // transfert) ne reste pas sous le clavier de l'agent.
    let legs_closed = registry.cut_legs(&request.requested_by, OffsetDateTime::now_utc());
    let event = AuditEvent::new("desktop.ai_session.open")
        .target("machine", machine.id)
        .details(json!({
            "request_id": request.id,
            "machine_id": machine.id,
            "session_id": grant.session_id,
            "duration_minutes": minutes,
            "consent_mode": format!("{:?}", group.consent_mode).to_lowercase(),
            "joined": !new,
            "browser_legs_closed": legs_closed,
        }));
    if let Err(error) = state.db().record_audit(&scope, event).await {
        // Pas d'action sans trace : la session est refermée tout de suite.
        tracing::error!(?error, "ouverture d'une session d'agent IA non journalisée");
        finish(state, &session, "ouverture non journalisée").await;
        return Err(OpenRefusal::new(
            "open_failed",
            "ouverture non journalisée : session refermée",
        ));
    }
    spawn_watch(state.clone(), Arc::clone(&session));
    Ok(grant.session_id)
}

/// Surveille l'échéance et la fin de la session du relais.
fn spawn_watch(state: ApiState, session: Arc<AiDesktopSession>) {
    tokio::spawn(async move {
        let left = session.deadline - OffsetDateTime::now_utc();
        let left = Duration::try_from(left).unwrap_or(Duration::ZERO);
        let reason = tokio::select! {
            () = tokio::time::sleep(left) => "échéance de la session atteinte".to_owned(),
            reason = session.viewer.wait_closed() => reason,
        };
        finish(&state, &session, &reason).await;
    });
}

/// Termine une session (une seule fois) : retirée du registre, spectateur interne parti (la
/// session du relais est terminée pour tous si elle avait été ouverte pour l'agent IA), demande
/// close et auditée (`desktop.ai_session.close`).
pub(crate) async fn finish(state: &ApiState, session: &AiDesktopSession, reason: &str) {
    if session.finished.swap(true, Ordering::AcqRel) {
        return;
    }
    lock(&state.ai_desktop().sessions).remove(&session.request_id);
    // La session du relais est peut-être déjà finie : son motif est le vrai.
    let reason = session.viewer.closed().unwrap_or_else(|| reason.to_owned());
    session.viewer.leave(session.opened, &reason).await;
    let actions = session.actions.load(Ordering::Acquire);
    match state
        .db()
        .close_ai_desktop_session(&session.scope, session.request_id, &reason, actions)
        .await
    {
        Ok(_) => {}
        Err(error) => {
            tracing::error!(?error, request_id = %session.request_id, "fin de session d'agent IA non enregistrée");
        }
    }
}

/// Ferme les sessions d'agent IA de l'organisation (dépannage visuel désactivé).
pub(crate) async fn close_org(state: &ApiState, org: &OrgId, reason: &str) {
    for session in state.ai_desktop().sessions_of(org) {
        finish(state, &session, reason).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine() -> MachineId {
        MachineId(Uuid::new_v4())
    }

    /// Issue #49 : seule la vue du bureau d'une machine tenue par l'agent IA reste permise ; un
    /// terminal sur cette machine, ou toute jambe sur un autre poste, ne l'est pas.
    #[test]
    fn pendant_une_session_seule_la_vue_du_bureau_de_l_agent_est_permise() {
        let org = OrgId::new("org-a").expect("org");
        let other_org = OrgId::new("org-b").expect("org");
        let held = machine();
        let elsewhere = machine();
        let live = vec![(org.clone(), held)];
        assert!(leg_permitted(&[], &org, ChannelKind::Terminal, elsewhere));
        assert!(leg_permitted(&live, &org, ChannelKind::Desktop, held));
        assert!(!leg_permitted(&live, &org, ChannelKind::Terminal, held));
        assert!(!leg_permitted(&live, &org, ChannelKind::Files, held));
        assert!(!leg_permitted(&live, &org, ChannelKind::Desktop, elsewhere));
        assert!(!leg_permitted(
            &live,
            &other_org,
            ChannelKind::Desktop,
            held
        ));
    }

    /// Issue #49 : l'ouverture d'une session coupe les jambes de la personne hors vue du bureau
    /// tenu, pas celles d'un collègue ; une jambe terminée n'est plus inscrite.
    #[test]
    fn l_ouverture_d_une_session_coupe_les_jambes_de_la_personne() {
        let registry = AiDesktopSessions::default();
        let org = OrgId::new("org-a").expect("org");
        let held = machine();
        let elsewhere = machine();
        let leg = |user: &str, kind, on| {
            let token = CancellationToken::new();
            let id = registry.register_leg(user.to_owned(), org.clone(), kind, on, token.clone());
            (id, token)
        };
        let (_, terminal_elsewhere) = leg("alice", ChannelKind::Terminal, elsewhere);
        let (_, terminal_held) = leg("alice", ChannelKind::Terminal, held);
        let (_, desktop_held) = leg("alice", ChannelKind::Desktop, held);
        let (ended, files_ended) = leg("alice", ChannelKind::Files, elsewhere);
        let (_, colleague) = leg("bob", ChannelKind::Terminal, elsewhere);
        registry.unregister_leg(ended);

        let cut = registry.cut_legs_with("alice", &[(org.clone(), held)]);
        assert_eq!(cut, 2);
        assert!(terminal_elsewhere.is_cancelled());
        assert!(terminal_held.is_cancelled());
        assert!(!desktop_held.is_cancelled());
        assert!(!files_ended.is_cancelled());
        assert!(!colleague.is_cancelled());
        // Déjà coupées : pas comptées deux fois.
        assert_eq!(registry.cut_legs_with("alice", &[(org, held)]), 0);
    }

    #[test]
    fn le_nom_affiche_au_poste_dit_qu_il_s_agit_d_un_agent_ia() {
        let name = consent_name("alice@exemple.fr");
        assert!(name.starts_with("Agent IA"));
        assert!(name.contains("alice@exemple.fr"));
    }
}
