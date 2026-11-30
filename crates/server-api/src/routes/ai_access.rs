//! Accès des agents IA (serveur MCP, ADR 0018 et 0022) : réglages de l'organisation, tous désactivés
//! par défaut. Lus par tout membre, changés par owner et admin (audité `ai_access.update`).

use axum::Json;
use rmm_server_core::repo::ai_access::AiAccessSettings;

use crate::auth::{ApiJson, Need, need};
use crate::dto::{AiAccessDto, AiAccessUpdateDto};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

impl From<AiAccessSettings> for AiAccessDto {
    fn from(settings: AiAccessSettings) -> Self {
        Self {
            enabled: settings.enabled,
            actions_enabled: settings.actions_enabled,
            desktop_enabled: settings.desktop_enabled,
        }
    }
}

/// Réglages demandés : un réglage absent garde sa valeur courante, ramenée à ce que permet le
/// réglage dont il dépend ; une combinaison explicite incohérente est refusée.
fn resolve(current: AiAccessSettings, update: AiAccessUpdateDto) -> AiAccessSettings {
    let actions_enabled = update
        .actions_enabled
        .unwrap_or(current.actions_enabled && update.enabled);
    let desktop_enabled = update
        .desktop_enabled
        .unwrap_or(current.desktop_enabled && actions_enabled);
    AiAccessSettings {
        enabled: update.enabled,
        actions_enabled,
        desktop_enabled,
    }
}

/// Réglages d'accès des agents IA de l'organisation (lecture, actions, dépannage visuel).
#[utoipa::path(
    get,
    path = "/ai-access",
    tag = "accès des agents IA",
    responses((status = 200, body = AiAccessDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn get_ai_access(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
) -> Result<Json<AiAccessDto>, ApiError> {
    let settings = state.db().ai_access_settings(&ctx.scope).await?;
    Ok(Json(settings.into()))
}

/// Change les réglages d'accès des agents IA (audité). Coupés, ils s'appliquent dès l'appel
/// suivant du serveur MCP et dès la validation suivante, quels que soient les jetons déjà émis.
#[utoipa::path(
    put,
    path = "/ai-access",
    tag = "accès des agents IA",
    request_body = AiAccessUpdateDto,
    responses(
        (status = 200, body = AiAccessDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody)
    )
)]
pub(crate) async fn set_ai_access(
    Need(ctx, _): Need<need::ManageAiAccess>,
    state: State,
    ApiJson(body): ApiJson<AiAccessUpdateDto>,
) -> Result<Json<AiAccessDto>, ApiError> {
    let current = state.db().ai_access_settings(&ctx.scope).await?;
    let settings = resolve(current, body);
    state
        .db()
        .set_ai_access_settings(&ctx.scope, settings)
        .await?;
    if !settings.desktop_enabled {
        // Dépannage visuel coupé : les sessions d'agent IA ouvertes se ferment aussitôt.
        crate::ai_desktop::close_org(
            &state,
            ctx.scope.org_id(),
            "dépannage visuel désactivé pour l'organisation",
        )
        .await;
    }
    Ok(Json(settings.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(enabled: bool, actions: bool, desktop: bool) -> AiAccessSettings {
        AiAccessSettings {
            enabled,
            actions_enabled: actions,
            desktop_enabled: desktop,
        }
    }

    fn update(enabled: bool, actions: Option<bool>, desktop: Option<bool>) -> AiAccessUpdateDto {
        AiAccessUpdateDto {
            enabled,
            actions_enabled: actions,
            desktop_enabled: desktop,
        }
    }

    #[test]
    fn un_reglage_absent_garde_sa_valeur_dans_la_limite_de_son_parent() {
        // Compatibilité v1 : `{enabled}` seul garde les actions…
        assert_eq!(
            resolve(settings(true, true, false), update(true, None, None)),
            settings(true, true, false)
        );
        // … mais couper la lecture coupe tout.
        assert_eq!(
            resolve(settings(true, true, true), update(false, None, None)),
            settings(false, false, false)
        );
        assert_eq!(
            resolve(settings(true, true, true), update(true, Some(false), None)),
            settings(true, false, false)
        );
        // Combinaison explicite incohérente : rendue telle quelle, refusée par la couche d'accès.
        assert!(
            resolve(
                settings(false, false, false),
                update(false, Some(true), None)
            )
            .validated()
            .is_err()
        );
    }
}
