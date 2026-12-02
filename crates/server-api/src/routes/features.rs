//! Interrupteurs des fonctionnalités de l'organisation (ADR 0026).
//!
//! - `GET /features` (tout membre : la console dit pourquoi une fonctionnalité manque) ;
//! - `PUT /features` (owner, admin : `ManageFeatures`, audité `org_features.update`).
//!
//! Un interrupteur coupé s'applique dès la requête suivante (la chaîne d'authentification relit les
//! interrupteurs à chaque requête) ; les sessions ouvertes de la fonctionnalité sont fermées.

use axum::Json;
use rmm_protocol::relay::ChannelKind;
use rmm_server_core::{OrgFeature, OrgFeatures};

use crate::auth::{ApiJson, Need, need};
use crate::dto_features::OrgFeaturesDto;
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Interrupteurs des fonctionnalités de l'organisation (tous activés par défaut).
#[utoipa::path(
    get,
    path = "/features",
    tag = "fonctionnalités de l'organisation",
    responses((status = 200, body = OrgFeaturesDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn get_features(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
) -> Result<Json<OrgFeaturesDto>, ApiError> {
    let features = state.db().org_features(&ctx.scope).await?;
    Ok(Json(features.into()))
}

/// Active ou coupe les fonctionnalités de l'organisation (audité). Une fonctionnalité coupée est
/// refusée à tous les rôles dès la requête suivante, et ses sessions ouvertes sont fermées.
#[utoipa::path(
    put,
    path = "/features",
    tag = "fonctionnalités de l'organisation",
    request_body = OrgFeaturesDto,
    responses(
        (status = 200, body = OrgFeaturesDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody)
    )
)]
pub(crate) async fn set_features(
    Need(ctx, _): Need<need::ManageFeatures>,
    state: State,
    ApiJson(body): ApiJson<OrgFeaturesDto>,
) -> Result<Json<OrgFeaturesDto>, ApiError> {
    let features = OrgFeatures::from(body);
    let previous = state.db().set_org_features(&ctx.scope, features).await?;
    for feature in previous.switched_off(&features) {
        close_sessions(&state, &ctx.scope, feature).await;
    }
    Ok(Json(features.into()))
}

/// Ferme ce qui reste ouvert d'une fonctionnalité qu'on vient de couper : sessions du relais
/// (terminal, bureau, transferts) et, pour la prise en main, le dépannage visuel des agents IA.
/// Commandes, paquets et journaux n'ont pas de session : le refus suffit.
async fn close_sessions(state: &ApiState, scope: &rmm_server_core::OrgScope, feature: OrgFeature) {
    let (kind, reason) = match feature {
        OrgFeature::RemoteControl => {
            crate::ai_desktop::close_org(
                state,
                scope.org_id(),
                "prise en main désactivée pour l'organisation",
            )
            .await;
            (
                ChannelKind::Desktop,
                "prise en main désactivée pour l'organisation",
            )
        }
        OrgFeature::Terminal => (
            ChannelKind::Terminal,
            "terminal désactivé pour l'organisation",
        ),
        OrgFeature::Files => (
            ChannelKind::Files,
            "transfert de fichiers désactivé pour l'organisation",
        ),
        OrgFeature::Scripts | OrgFeature::Packages | OrgFeature::EventLogs => return,
    };
    state
        .relay()
        .close_org_sessions(scope.org_id(), kind, reason);
}
