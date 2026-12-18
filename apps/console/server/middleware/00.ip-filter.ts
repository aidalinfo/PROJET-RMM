// Filtrage par IP source de toute requête vers la console (CDC S14, §7.6) : pages, API et fichiers.
// Configuration : RMM_TRUSTED_PROXIES (proxys de confiance, CIDR) et RMM_CONSOLE_ALLOWED_CIDRS (liste
// de l'instance, vide = non restreint). Une plage invalide empêche le démarrage (échec fermé).
import { getRequestHeaders } from 'h3'

import { BRAND_MARK_PATH } from '../lib/email/brand-mark'
import { DOWNLOAD_PAGE_IP_EXEMPT_PATHS, LEAD_IP_EXEMPT_PATHS, DOWNLOAD_PAGE_IP_EXEMPT_PATTERNS, DOWNLOAD_PAGE_IP_EXEMPT_PREFIXES } from '../lib/download-page-exemptions'
import { createIpFilterHandler } from '../lib/ip-filter-handler'
import { loadIpFilterConfig, organizationCheckApplies, type OrgIpAllowlist } from '../lib/ip-filter'
import { mcpIpExemptions } from '../lib/mcp-oauth'
import { serverAuth, serverClosedOrganizations, serverOrgIpAllowlist } from '../utils/auth'

// Routes laissées hors de la liste de l'organisation active : elles ne lisent aucune donnée de
// l'organisation et permettent de changer d'organisation ou de se déconnecter depuis une IP refusée.
const ORG_CHECK_EXEMPT = new Set(['/api/auth/get-session', '/api/auth/sign-out', '/api/auth/organization/list', '/api/auth/organization/set-active'])

// La base n'est ouverte qu'au premier usage (pas au chargement du module).
function lazyOrgAllowlist(): OrgIpAllowlist {
  return { enabled: true, allowedCidrs: (organizationId) => serverOrgIpAllowlist().allowedCidrs(organizationId) }
}

// Webhook Stripe (facturation, lot 12) : envoyé depuis les adresses de Stripe, il ne peut pas être
// soumis à la liste d'IP de l'instance ; chaque événement est authentifié par sa signature (sans
// facturation configurée, la route n'existe pas : 404). Même exemption dans le Caddyfile.
//
// Serveur d'autorisation du MCP (spec MCP §4.4, décision du commanditaire du 2026-11-30) : les points
// qu'appellent les SERVEURS des clients MCP (claude.ai, ChatGPT) — découverte, inscription, jeton,
// révocation, JWKS — sont hors listes d'IP, de l'instance comme de l'organisation. Connexion,
// consentement et `authorize` restent filtrés ; ce filtre n'y applique que la liste de l'organisation
// active, mais le jeton porte toutes les organisations à accès IA activé : l'autorisation contrôle en plus
// la liste de chacune d'elles (`mcp-consent-ip.ts`, garde de `auth.ts`, issue #150). Liste dans `mcp-oauth.ts`, même exemption dans le Caddyfile ;
// seulement quand le MCP est servi (`RMM_MCP_RESOURCE`, comme `RMM_MCP_PUBLIC_PATHS` pour Caddy).
//
// Page publique de téléchargement de l'agent Android (ADR 0027, décision du commanditaire du
// 2026-12-02) : la page `/d/<identifiant>`, ses appels publics et ses fichiers statiques, hors listes de
// l'instance et de l'organisation. Liste dans `download-page-exemptions.ts`, même exemption dans le Caddyfile.
//
// Signe des courriels (#138) : le PNG statique `/email/rmm-hub.png`, chargé par le proxy d'images du
// webmail du destinataire (adresses de Google, Microsoft…). Chemin exact, fichier public sans donnée ;
// même exemption dans le Caddyfile. Exemption demandée par la consigne de la tâche (#138), à confirmer
// par le commanditaire. Le logo PALMI des courriels (lot 5, #166) est sous `/brand`, déjà exempté : l'ancien
// signe reste servi pour les courriels déjà envoyés.
//
// Formulaires du site public (#205) : `/api/public/lead`, appelé depuis les navigateurs des visiteurs du site ;
// voir `download-page-exemptions.ts`, même exemption dans le Caddyfile.
const MCP = mcpIpExemptions()
const EXEMPT_PATHS = new Set(['/api/auth/stripe/webhook', BRAND_MARK_PATH, ...LEAD_IP_EXEMPT_PATHS, ...MCP.paths, ...DOWNLOAD_PAGE_IP_EXEMPT_PATHS])

export default createIpFilterHandler({
  config: loadIpFilterConfig(),
  exemptPaths: EXEMPT_PATHS,
  exemptPrefixes: [...MCP.prefixes, ...DOWNLOAD_PAGE_IP_EXEMPT_PREFIXES],
  exemptPatterns: DOWNLOAD_PAGE_IP_EXEMPT_PATTERNS,
  // Listes par organisation : table `rmm.ip_allowlist_entries` des services Rust, lue dès qu'elle existe.
  orgAllowlist: lazyOrgAllowlist(),
  // Organisation résiliée (issue #234, rmm.organization_contracts) : fermée dès la fin de contrat. Les
  // chemins de ORG_CHECK_EXEMPT restent ouverts : la personne peut changer d'organisation ou se déconnecter.
  closedOrganization: (organizationId) => serverClosedOrganizations().isClosed(organizationId),
  activeOrganization: async (event) => {
    // Liste de l'organisation : sur l'API seulement (les fichiers de l'interface ne portent aucune donnée),
    // et seulement pour une requête munie d'un cookie de session. Le chemin est normalisé (décodage,
    // `//`, `..`) avant le test : `/%61pi/…` ou `//api/…` ne contournent pas la liste.
    if (!organizationCheckApplies(event.path, ORG_CHECK_EXEMPT)) return null
    if (!getRequestHeaders(event).cookie?.includes('session_token')) return null
    const session = await serverAuth().api.getSession({ headers: new Headers(getRequestHeaders(event) as Record<string, string>) })
    return (session?.session as { activeOrganizationId?: string | null } | undefined)?.activeOrganizationId ?? null
  },
  // `path` arrive sans chaîne de requête ni jeton (`pathForLog`) : `/reset-password/<jeton>`,
  // `?token=…` et `/invitation/<id>` n'entrent jamais dans le journal.
  onReject: ({ clientIp, path, reason }) => {
    console.warn(JSON.stringify({ ipFilter: { rejected: true, clientIp, path, reason } }))
  },
})
