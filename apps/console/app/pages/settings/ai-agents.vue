<script setup lang="ts">
// Paramètres › Agents IA (spec 2026-11-30-mcp-design §4.1) : brancher un agent (Claude Code, claude.ai,
// tout client MCP) sur le serveur MCP du RMM, et retirer les accès déjà donnés.
//
// - L'URL du serveur MCP est la RESSOURCE annoncée par la console elle-même (document RFC 9728
//   `/.well-known/oauth-protected-resource`) : celle que rmm-server attend dans `aud`.
// - « Mes connexions » : clients autorisés par la personne (`/api/console/mcp-clients`) ; « Révoquer »
//   supprime consentement et jetons (un jeton d'accès déjà émis expire en 5 minutes au plus).
// - Ce qu'un agent lit dépend du réglage « Accès des agents IA » de chaque organisation (owner/admin), et
//   la liste d'IP de l'organisation ne s'applique pas aux agents IA : dit en clair.
import { formatDateTime } from '~/utils/parc-format'

interface McpConnection {
  clientId: string
  name: string
  host: string | null
  createdAt: string
}

const { t, locale } = useI18n()
const toast = useToast()

useBreadcrumbs(['nav.settings', 'settings.nav.aiAgents'])
useHead({ title: () => t('settings.nav.aiAgents') })

const fallbackUrl = import.meta.client ? `${window.location.origin}/mcp` : '/mcp'
const serverUrl = ref(fallbackUrl)
async function loadResource() {
  try {
    const doc = await $fetch<{ resource?: string }>('/.well-known/oauth-protected-resource')
    if (typeof doc.resource === 'string' && doc.resource) serverUrl.value = doc.resource
  } catch {
    // Document indisponible : l'adresse de la console suffit (même origine que la ressource).
  }
}
void loadResource()

const claudeCodeCommand = computed(() => `claude mcp add --transport http rmm ${serverUrl.value}`)

const copied = ref<'url' | 'command' | null>(null)
async function copy(kind: 'url' | 'command') {
  try {
    await navigator.clipboard.writeText(kind === 'url' ? serverUrl.value : claudeCodeCommand.value)
    copied.value = kind
  } catch {
    copied.value = null
  }
}

const connections = ref<McpConnection[]>([])
const state = ref<'pending' | 'success' | 'error'>('pending')
async function load() {
  try {
    connections.value = await $fetch<McpConnection[]>('/api/console/mcp-clients')
    state.value = 'success'
  } catch {
    state.value = 'error'
  }
}
void load()

const revoking = ref<string | null>(null)
async function revoke(c: McpConnection) {
  revoking.value = c.clientId
  try {
    await $fetch(`/api/console/mcp-clients/${encodeURIComponent(c.clientId)}`, { method: 'DELETE' })
    connections.value = connections.value.filter((x) => x.clientId !== c.clientId)
    toast.add({ title: t('mcp.agents.revoked', { name: c.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch {
    toast.add({ title: t('mcp.agents.revokeFailed'), color: 'error' })
    await load()
  } finally {
    revoking.value = null
  }
}
</script>

<template>
  <SettingsShell>
    <SettingsCard :title="$t('mcp.agents.server.title')" :description="$t('mcp.agents.server.description')">
      <div class="pt-3 pb-4 flex flex-col gap-5">
        <div class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('mcp.agents.server.url') }}</span>
          <div class="flex gap-2">
            <code class="flex-1 min-w-0 px-3 py-2 rounded-(--radius-sm) bg-(--surface-2) font-mono text-[12.5px] break-all select-all" data-test="mcp-url">{{ serverUrl }}</code>
            <button type="button" class="rmm-btn" :title="$t('parc.copy')" data-test="copy-url" @click="copy('url')"><RmmIcon :name="copied === 'url' ? 'check' : 'content-copy'" :size="18" /></button>
          </div>
        </div>

        <div class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('mcp.agents.claudeCode.title') }}</span>
          <div class="relative rounded-(--radius-sm) bg-(--term-bg) text-[oklch(0.92_0.01_260)]">
            <pre class="m-0 px-3.5 py-3 pr-12 font-mono text-[12.5px] whitespace-pre-wrap break-all" data-test="mcp-command">{{ claudeCodeCommand }}</pre>
            <button type="button" class="absolute top-2 right-2 size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-inherit cursor-pointer hover:bg-[oklch(1_0_0/.08)]" :title="$t('parc.copy')" data-test="copy-command" @click="copy('command')">
              <RmmIcon :name="copied === 'command' ? 'check' : 'content-copy'" :size="18" />
            </button>
          </div>
          <span class="text-xs text-(--text-3)">{{ $t('mcp.agents.claudeCode.help') }}</span>
        </div>

        <div class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('mcp.agents.claudeAi.title') }}</span>
          <ol class="m-0 pl-5 flex flex-col gap-1 text-[13px] text-(--text-2)" data-test="mcp-claude-ai">
            <li v-for="k in ['open', 'add', 'url', 'connect']" :key="k">{{ $t(`mcp.agents.claudeAi.steps.${k}`) }}</li>
          </ol>
        </div>

        <div role="note" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--surface-2) text-[13px]" data-test="mcp-access-note">
          <RmmIcon name="info" :size="18" class="text-(--text-2)" />
          <span class="flex flex-col gap-1">
            <span>{{ $t('mcp.agents.access.organizations') }}</span>
            <span>{{ $t('mcp.agents.access.ipAllowlist') }}</span>
            <span>{{ $t('mcp.agents.access.readOnly') }}</span>
          </span>
        </div>
      </div>
    </SettingsCard>

    <SettingsCard :title="$t('mcp.agents.connections.title')" :description="$t('mcp.agents.connections.description')">
      <p v-if="state === 'pending'" class="m-0 py-4 text-(--text-2)">{{ $t('common.loading') }}</p>
      <div v-else-if="state === 'error'" class="py-4">
        <FormError :message="$t('mcp.agents.connections.loadError')" />
      </div>
      <p v-else-if="!connections.length" class="m-0 py-4 text-[13px] text-(--text-2)" data-test="mcp-no-connections">{{ $t('mcp.agents.connections.empty') }}</p>
      <template v-else>
        <SettingsRow
          v-for="(c, i) in connections"
          :key="c.clientId"
          :first="i === 0"
          icon="hub"
          :label="c.name"
          :description="$t('mcp.agents.connections.meta', { host: c.host ?? c.clientId, date: formatDateTime(c.createdAt, locale) })"
          :data-test="`mcp-connection-${c.clientId}`"
        >
          <button type="button" class="rmm-btn" :disabled="revoking === c.clientId" :data-test="`mcp-revoke-${c.clientId}`" @click="revoke(c)">
            <RmmIcon name="block" :size="18" />{{ $t('mcp.agents.connections.revoke') }}
          </button>
        </SettingsRow>
      </template>
    </SettingsCard>
  </SettingsShell>
</template>
