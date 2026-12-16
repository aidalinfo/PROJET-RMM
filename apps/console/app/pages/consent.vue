<script setup lang="ts">
// Écran de consentement du serveur MCP (spec 2026-11-30-mcp-design §4.1) : le seul moment où la personne
// peut dire non à un agent IA. Le fournisseur OAuth (`@better-auth/oauth-provider`) y renvoie tant
// qu'aucun consentement ne couvre la demande ; l'URL porte la requête d'autorisation SIGNÉE, vérifiée par
// le serveur avant d'en montrer quoi que ce soit (`/api/console/mcp-consent`, mcp-handlers.ts). La
// décision part vers le fournisseur (`POST /api/auth/oauth2/consent`), qui rend l'URL à suivre : le
// client (code ou `access_denied`).
//
// L'écran dit quelles organisations l'agent pourra lire : celles de la personne dont l'accès des agents
// IA est activé (rmm-server le revérifie à chaque appel). Lecture seule, sauf si le client demande la
// portée `rmm:actions` (MCP v2) : l'écran l'annonce alors, en disant que chaque action proposée attendra
// la validation de la personne dans la console.

interface ConsentInfo {
  clientName: string
  redirectHost: string
  organizations: { id: string; name: string; role: string }[]
  /** Portées demandées ; absent d'un serveur antérieur à la v2 (lecture seule). */
  scopes?: string[]
}

/** Même valeur que `MCP_ACTIONS_SCOPE` (server/lib/mcp-oauth.ts). */
const ACTIONS_SCOPE = 'rmm:actions'

definePageMeta({ layout: 'auth' })

const { t } = useI18n()
const { user } = useConsole()

useHead({
  title: () => t('mcp.consent.pageTitle'),
  // L'URL porte la demande signée : elle ne part vers aucun tiers en Referer.
  meta: [{ name: 'referrer', content: 'no-referrer' }],
})

// La chaîne BRUTE de l'adresse (pas `route.query`, qui regrouperait ou réencoderait les paramètres) :
// c'est elle que le fournisseur a signée.
const oauthQuery = import.meta.client ? window.location.search.replace(/^\?/, '') : ''
const hasRequest = new URLSearchParams(oauthQuery).has('sig')

const info = ref<ConsentInfo | null>(null)
// `ipDenied` : la liste d'IP d'une organisation que l'agent pourrait lire refuse l'adresse (issue #150).
const state = ref<'pending' | 'ready' | 'invalid' | 'ipDenied'>(hasRequest ? 'pending' : 'invalid')
const busy = ref(false)
const failed = ref(false)

// Ce que l'écran annonce : la ligne « Proposer des actions » seulement si la portée est demandée, et
// alors plus « lecture seule » (ce serait faux), mais « rien sans votre validation ».
const abilities = computed(() =>
  info.value?.scopes?.includes(ACTIONS_SCOPE) ? ['read', 'actions', 'noDirectAction', 'role'] : ['read', 'readOnly', 'role'],
)

async function load() {
  if (!hasRequest) return
  try {
    info.value = await $fetch<ConsentInfo>('/api/console/mcp-consent', { query: { oauth_query: oauthQuery } })
    state.value = 'ready'
  } catch (error) {
    state.value = (error as { data?: { data?: { code?: string } } })?.data?.data?.code === 'IP_NOT_ALLOWED' ? 'ipDenied' : 'invalid'
  }
}
void load()

async function decide(accept: boolean) {
  busy.value = true
  failed.value = false
  try {
    const res = await $fetch<{ url?: string; uri?: string }>('/api/auth/oauth2/consent', { method: 'POST', body: { accept, oauth_query: oauthQuery } })
    const target = res.url ?? res.uri
    if (!target) throw new Error('consent: no redirect')
    await navigateTo(target, { external: true, replace: true })
  } catch {
    failed.value = true
    busy.value = false
  }
}
</script>

<template>
  <AuthHeading :title="info ? $t('mcp.consent.title', { name: info.clientName }) : $t('mcp.consent.pageTitle')" :subtitle="$t('mcp.consent.subtitle')" />

  <p v-if="state === 'pending'" class="m-0 text-(--text-2)">{{ $t('common.loading') }}</p>

  <div v-else-if="state === 'ipDenied'" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-ui" data-test="consent-ip-denied">
    <RmmIcon name="error" :size="18" class="text-(--err)" />
    <span>{{ $t('mcp.consent.ipNotAllowed') }}</span>
  </div>

  <div v-else-if="state === 'invalid' || !info" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-ui" data-test="consent-invalid">
    <RmmIcon name="error" :size="18" class="text-(--err)" />
    <span>{{ $t('mcp.consent.invalid') }}</span>
  </div>

  <div v-else class="flex flex-col gap-5" data-test="consent">
    <div class="flex flex-col gap-1 px-3.5 py-3 rounded-(--radius-sm) bg-(--surface-2) font-mono text-ui">
      <span data-test="consent-client">{{ $t('mcp.consent.client', { name: info.clientName }) }}</span>
      <span data-test="consent-host">{{ $t('mcp.consent.host', { host: info.redirectHost }) }}</span>
    </div>

    <div class="flex flex-col gap-2">
      <span class="rmm-label">{{ $t('mcp.consent.can') }}</span>
      <span v-for="k in abilities" :key="k" class="flex items-start gap-2 text-ui text-(--text-2)" :data-test="`consent-ability-${k}`">
        <RmmIcon name="check-circle" :size="17" class="text-(--accent-strong) mt-px" />{{ $t(`mcp.consent.abilities.${k}`) }}
      </span>
    </div>

    <div class="flex flex-col gap-2">
      <span class="rmm-label">{{ $t('mcp.consent.organizations') }}</span>
      <ul v-if="info.organizations.length" class="m-0 p-0 list-none flex flex-col gap-1" data-test="consent-orgs">
        <li v-for="o in info.organizations" :key="o.id" class="flex items-center justify-between gap-3 h-9 px-3 rounded-(--radius-sm) border border-(--border) text-ui">
          <span class="font-medium truncate">{{ o.name }}</span>
          <span class="text-(--text-3)">{{ $te(`roles.${o.role}`) ? $t(`roles.${o.role}`) : o.role }}</span>
        </li>
      </ul>
      <div v-else role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="consent-no-orgs">
        <RmmIcon name="warning" :size="18" class="text-(--warn)" />
        <span>{{ $t('mcp.consent.noOrganizations') }}</span>
      </div>
    </div>

    <p class="m-0 text-ui text-(--text-3)">{{ $t('mcp.consent.revoke', { email: user?.email ?? '' }) }}</p>
    <FormError :message="failed ? $t('mcp.consent.failed') : null" />

    <div class="flex justify-end gap-2.5">
      <button type="button" class="rmm-btn" :disabled="busy" data-test="consent-deny" @click="decide(false)">{{ $t('mcp.consent.deny') }}</button>
      <button type="button" class="rmm-btn rmm-btn--primary" :disabled="busy" data-test="consent-approve" @click="decide(true)">{{ $t('mcp.consent.approve') }}</button>
    </div>
  </div>
</template>
