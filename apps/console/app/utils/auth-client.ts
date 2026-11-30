// Client Better Auth de la console (mêmes rôles que le serveur : shared/access.ts).
//
// `oauthProviderClient` (serveur d'autorisation du MCP) : sur une page ouverte par le fournisseur OAuth
// (`/login?…&sig=…`), il joint la demande d'autorisation signée (`oauth_query`) aux requêtes POST de
// Better Auth ; la connexion reprend alors l'autorisation au lieu d'ouvrir la console.
import { oauthProviderClient } from '@better-auth/oauth-provider/client'
import { adminClient, jwtClient, organizationClient, twoFactorClient } from 'better-auth/client/plugins'
import { createAuthClient } from 'better-auth/vue'

import { ac, roles } from '#shared/access'

export const authClient = createAuthClient({
  plugins: [
    organizationClient({ ac, roles }),
    adminClient(),
    twoFactorClient({
      onTwoFactorRedirect() {
        // Demande d'autorisation OAuth en cours : sa requête signée suit jusqu'à la vérification du code.
        void navigateTo(`/login/two-factor${oauthSearch()}`)
      },
    }),
    jwtClient(),
    oauthProviderClient(),
  ],
})

/**
 * Chaîne de requête BRUTE de la page si elle porte une demande d'autorisation OAuth signée (`sig`), vide
 * sinon : à reprendre telle quelle d'un écran de connexion à l'autre (la signature porte sur elle).
 */
export function oauthSearch(): string {
  if (typeof window === 'undefined') return ''
  return new URLSearchParams(window.location.search).has('sig') ? window.location.search : ''
}

/** URL rendue par le fournisseur OAuth après une connexion (`{ redirect: true, url }`), sinon `null`. */
export function oauthRedirectUrl(data: unknown): string | null {
  if (!data || typeof data !== 'object') return null
  const { redirect, url } = data as { redirect?: unknown; url?: unknown }
  return redirect === true && typeof url === 'string' && url ? url : null
}

/** La demande d'autorisation signée de la page a-t-elle expiré (`exp`, en secondes) ? */
export function oauthRequestExpired(now = Date.now()): boolean {
  if (typeof window === 'undefined') return false
  const params = new URLSearchParams(window.location.search)
  const exp = Number(params.get('exp'))
  return params.has('sig') && Number.isFinite(exp) && exp * 1000 < now
}

/** Refus du fournisseur OAuth : demande signée expirée ou altérée (`invalid_signature`). */
export function isOAuthSignatureError(error: unknown): boolean {
  return !!error && typeof error === 'object' && (error as { error?: unknown }).error === 'invalid_signature'
}
