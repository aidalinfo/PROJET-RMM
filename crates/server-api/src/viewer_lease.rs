//! Autorisation à échéance des jambes spectateur du relais (#99).
//!
//! La jambe d'un navigateur (terminal, bureau, fichiers) passe la chaîne de l'API à l'ouverture du
//! WebSocket. Elle reçoit ensuite une autorisation qui expire avec le jeton présenté (`exp`, plus la
//! tolérance du vérificateur) ; le navigateur la renouvelle sur la jambe avec un jeton neuf, que
//! [`ApiViewerAuthority`] fait passer par la **même chaîne** qu'une requête :
//!
//! - jeton vérifié, rôle relu par la console dans `member` à l'émission : un membre retiré, banni
//!   ou dont la session est révoquée n'obtient plus de jeton, un membre rétrogradé obtient un rôle
//!   sans la capacité ;
//! - même organisation active et même utilisateur que l'ouverture ;
//! - liste d'IP de l'organisation relue pour l'adresse de la jambe ;
//! - interrupteurs de l'organisation et capacité de la route, refus audité (`authz.denied`).
//!
//! Fenêtre résiduelle : celle de l'ADR 0002 (5 min 10 s au plus après un retrait), au lieu d'une
//! durée sans limite.
//!
//! Issue #49 : la jambe est inscrite au registre des sessions d'agent IA tant qu'elle vit. Une
//! session de dépannage visuel qui s'ouvre pour le technicien la coupe aussitôt
//! ([`ViewerLease::revoked`]), et son renouvellement est refusé pendant la session, sauf la vue du
//! bureau d'une machine que tient l'agent ([`crate::ai_desktop::leg_permitted`]).

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rmm_protocol::relay::ChannelKind;
use rmm_server_core::{Capability, MachineId, OrgId};
use rmm_server_relay::authority::CancellationToken;
use rmm_server_relay::{RenewalDenied, ViewerAuthority, ViewerLease};
use time::OffsetDateTime;
use tokio::time::Instant;

use crate::ai_desktop::leg_permitted;
use crate::auth::{Ctx, authenticate_token};
use crate::dto_ai_actions::scope_user;
use crate::state::ApiState;

/// Tolérance ajoutée à `exp` : celle du vérificateur de jetons (`VerifierConfig::leeway`, 10 s). Le
/// navigateur présente un jeton neuf bien avant (renouvellement 30 s avant l'expiration).
pub(crate) const LEASE_LEEWAY: Duration = Duration::from_secs(10);

/// Revérifie le technicien d'une jambe spectateur avec le jeton neuf qu'il présente.
pub(crate) struct ApiViewerAuthority {
    state: ApiState,
    org: OrgId,
    user: String,
    ip: IpAddr,
    capability: Option<Capability>,
    kind: ChannelKind,
    machine: MachineId,
    /// Numéro d'inscription au registre des jambes (issue #49), retiré à la fin de la jambe.
    leg: u64,
}

impl Drop for ApiViewerAuthority {
    fn drop(&mut self) {
        self.state.ai_desktop().unregister_leg(self.leg);
    }
}

impl ApiViewerAuthority {
    /// Autorisation d'une jambe ouverte par `ctx` sur une session `kind` de `machine`, qui a passé
    /// la capacité `capability`. La jambe est inscrite au registre des sessions d'agent IA jusqu'à
    /// sa fin (la dernière copie de l'autorité).
    pub(crate) fn lease(
        state: &ApiState,
        ctx: &Ctx,
        capability: Option<Capability>,
        kind: ChannelKind,
        machine: MachineId,
    ) -> ViewerLease {
        let revoked = CancellationToken::new();
        let user = ctx.scope.actor().id();
        let org = ctx.scope.org_id().clone();
        let leg = state.ai_desktop().register_leg(
            user.clone(),
            org.clone(),
            kind,
            machine,
            revoked.clone(),
        );
        let authority = Self {
            state: state.clone(),
            org,
            user,
            ip: ctx.client_ip,
            capability,
            kind,
            machine,
            leg,
        };
        ViewerLease {
            valid_until: deadline(ctx.token_expires_at, unix_now()),
            authority: std::sync::Arc::new(authority),
            revoked,
        }
    }

    async fn check(&self, token: &str) -> Result<Instant, RenewalDenied> {
        let ctx = authenticate_token(&self.state, token, self.ip)
            .await
            .map_err(|error| RenewalDenied(error.code()))?;
        if ctx.scope.org_id() != &self.org {
            return Err(RenewalDenied("organization_changed"));
        }
        if ctx.scope.actor().id() != self.user {
            return Err(RenewalDenied("user_changed"));
        }
        if let Some(capability) = self.capability {
            ctx.require(&self.state, capability)
                .await
                .map_err(|error| RenewalDenied(error.code()))?;
        }
        // Issue #49 : pas de jambe sous le clavier d'un agent IA, hors vue du bureau qu'il tient.
        if let Some(user) = scope_user(&ctx.scope) {
            let live = self
                .state
                .ai_desktop()
                .live_for_user(user, OffsetDateTime::now_utc());
            if !leg_permitted(&live, &self.org, self.kind, self.machine) {
                return Err(RenewalDenied("ai_session_open"));
            }
        }
        Ok(deadline(ctx.token_expires_at, unix_now()))
    }
}

impl ViewerAuthority for ApiViewerAuthority {
    fn renew<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Instant, RenewalDenied>> + Send + 'a>> {
        Box::pin(self.check(token))
    }
}

/// Échéance d'une autorisation : expiration du jeton (secondes Unix) plus la tolérance, comptée
/// depuis maintenant. Sans expiration connue, ou déjà passée, l'échéance est immédiate.
fn deadline(expires_at: Option<i64>, now: i64) -> Instant {
    let remaining = expires_at
        .and_then(|exp| u64::try_from(exp.saturating_sub(now)).ok())
        .map_or(Duration::ZERO, |secs| {
            Duration::from_secs(secs) + LEASE_LEEWAY
        });
    Instant::now() + remaining
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_echeance_suit_l_expiration_du_jeton_avec_la_tolerance() {
        let now = 1_000_000;
        let before = Instant::now();
        let lease = deadline(Some(now + 300), now);
        assert!(lease >= before + Duration::from_secs(310));
        assert!(lease <= Instant::now() + Duration::from_secs(310));
        // Jeton déjà expiré ou expiration inconnue : échéance immédiate, sans tolérance.
        assert!(deadline(Some(now - 5), now) <= Instant::now());
        assert!(deadline(None, now) <= Instant::now());
    }
}
