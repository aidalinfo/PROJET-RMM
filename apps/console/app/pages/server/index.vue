<script setup lang="ts">
// Serveur (maquette §3.9, lot 11) : photographie de l'instance, en lecture seule, pour l'administrateur
// de l'instance. Deux sources : `GET /api/v1/instance/status` (rmm-server : parc, sessions, base,
// stockage, certificat du plan agent, dernière sauvegarde déclarée) et `GET /api/console/instance`
// (console : version, comptes, certificat TLS public). Écarts à la maquette (E22, docs/console) : ni
// courbe sur 24 heures, ni ressources de l'hôte, ni journal du serveur (N1 : la collecte et l'historique
// restent à Prometheus) ; ni « Sauvegarder maintenant » ni « Rechercher des mises à jour » (ces gestes
// se font sur l'hôte, par script).
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { OS_FAMILIES } from '~/utils/device-query'
import { formatBytes, formatDate, formatDateTime, intlLocale } from '~/utils/parc-format'
import { backupState, certificateState, durationParts, share, toneClass, type ServiceTone } from '~/utils/server-status'

type InstanceStatus = Schemas['InstanceStatusDto']

interface ConsoleInfo {
  console: { version: string; node: string; uptimeSeconds: number; production: boolean; smtpConfigured: boolean; billingConfigured: boolean; mcpEnabled: boolean }
  accounts: { users: number; instanceAdmins: number; twoFactorUsers: number; bannedUsers: number; organizations: number; activeSessions: number; signInsLast24h: number }
  tls: { host: string; validTo: string | null; validFrom: string | null; issuer: string | null; trusted: boolean | null; error: 'not_https' | 'unreachable' | null }
}

const { t, locale } = useI18n()
const api = useRmmClient()
const { isInstanceAdmin } = useConsole()

useBreadcrumbs(['nav.server'])
useHead({ title: () => t('server.title') })

const status = ref<InstanceStatus | null>(null)
const info = ref<ConsoleInfo | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)
const consoleError = ref(false)

async function load() {
  state.value = 'pending'
  consoleError.value = false
  const [rust, nitro] = await Promise.allSettled([api.GET('/instance/status'), $fetch<ConsoleInfo>('/api/console/instance')])
  if (nitro.status === 'fulfilled') info.value = nitro.value
  else consoleError.value = true
  if (rust.status === 'rejected' || rust.value.error || !rust.value.data) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(rust.status === 'rejected' ? rust.reason : rust.value.error))
    return
  }
  status.value = rust.value.data
  state.value = 'success'
}
onMounted(() => {
  if (isInstanceAdmin.value) void load()
})
watch(isInstanceAdmin, (admin) => {
  if (admin && !status.value) void load()
})

const num = (n: number) => new Intl.NumberFormat(intlLocale(locale.value)).format(n)
const bytes = (n: number | null | undefined) => (n == null ? '—' : formatBytes(n, locale.value))
const duration = (seconds: number) =>
  durationParts(seconds)
    .map((p) => t(`server.units.${p.unit}`, { n: p.value }))
    .join(' ')
const osLabel = (os: string | null | undefined) => (os && (OS_FAMILIES as readonly string[]).includes(os) ? t(`devices.os.${os}`) : t('server.osUnknown'))
const archLabel = (arch: string) => (['x86_64', 'aarch64'].includes(arch) ? t(`agentUpdates.arch.${arch}`) : arch)

const now = computed(() => (status.value ? new Date(status.value.generated_at) : new Date()))
const sessionsActive = computed(() => (status.value ? status.value.sessions.terminal + status.value.sessions.desktop + status.value.sessions.files : 0))

const kpis = computed(() => {
  const s = status.value
  if (!s) return []
  return [
    {
      key: 'agents',
      label: t('server.kpi.agents'),
      value: num(s.agent_plane.agents_connected),
      sub: t('server.kpi.agentsSub', { total: num(s.machines.total) }, s.machines.total),
    },
    {
      key: 'sessions',
      label: t('server.kpi.sessions'),
      value: num(sessionsActive.value),
      sub: t('server.kpi.sessionsSub', { terminal: num(s.sessions.terminal), desktop: num(s.sessions.desktop), files: num(s.sessions.files) }),
    },
    {
      key: 'uptime',
      label: t('server.kpi.uptime'),
      value: s.server.uptime_seconds == null ? '—' : duration(s.server.uptime_seconds),
      sub: s.server.started_at ? t('server.kpi.uptimeSub', { date: formatDateTime(s.server.started_at, locale.value) }) : '',
    },
    {
      key: 'version',
      label: t('server.kpi.version'),
      value: s.server.version,
      sub: info.value ? t('server.kpi.versionSub', { version: info.value.console.version }) : '',
    },
  ]
})

interface ServiceRow {
  key: string
  icon: string
  name: string
  detail: string
  tone: ServiceTone
  status: string
}

const services = computed<ServiceRow[]>(() => {
  const s = status.value
  if (!s) return []
  const rows: ServiceRow[] = []
  const db = s.database
  const migrationsOk = db.migrations_applied === db.migrations_embedded
  rows.push({
    key: 'database',
    icon: 'database',
    name: t('server.services.database'),
    detail: t('server.services.databaseDetail', {
      version: db.server_version,
      size: bytes(db.size_bytes),
      applied: num(db.migrations_applied),
      embedded: num(db.migrations_embedded),
    }),
    tone: migrationsOk ? 'ok' : 'warning',
    status: migrationsOk ? t('server.state.operational') : t('server.state.migrationsPending'),
  })
  rows.push({
    key: 'relay',
    icon: 'swap-horiz',
    name: t('server.services.relay'),
    detail: t('server.services.relayDetail', { sessions: num(sessionsActive.value), viewers: num(s.sessions.viewers) }),
    tone: 'ok',
    status: t('server.state.operational'),
  })
  // Certificat public de la console (Caddy, ACME) : lu par la console.
  if (info.value) {
    const tls = info.value.tls
    if (tls.error) {
      rows.push({
        key: 'consoleTls',
        icon: 'lock',
        name: t('server.services.consoleTls'),
        detail: t(`server.services.tlsError.${tls.error}`, { host: tls.host }),
        tone: 'neutral',
        status: t('server.state.unknown'),
      })
    } else {
      const cert = certificateState(tls.validTo, now.value)
      rows.push({
        key: 'consoleTls',
        icon: 'lock',
        name: t('server.services.consoleTls'),
        detail: [tls.host, tls.issuer, tls.trusted === false ? t('server.services.untrusted') : null].filter(Boolean).join(' · '),
        tone: tls.trusted === false && cert.tone === 'ok' ? 'warning' : cert.tone,
        status: certificateLabel(cert, tls.validTo),
      })
    }
  }
  const agentCert = certificateState(s.agent_plane.certificate_not_after, now.value)
  rows.push({
    key: 'agentTls',
    icon: 'verified-user',
    name: t('server.services.agentTls'),
    detail: [
      s.agent_plane.certificate_provided ? t('server.services.certProvided') : t('server.services.certGenerated'),
      s.agent_plane.certificate_sha256 ? `SHA-256 ${s.agent_plane.certificate_sha256.slice(0, 16)}…` : null,
    ]
      .filter(Boolean)
      .join(' · '),
    tone: agentCert.tone,
    status: certificateLabel(agentCert, s.agent_plane.certificate_not_after),
  })
  const last = s.backup.last
  const backup = backupState(last?.completed_at, now.value)
  rows.push({
    key: 'backup',
    icon: 'backup',
    name: t('server.services.backup'),
    detail: last
      ? [t('server.services.backupDetail', { date: formatDateTime(last.completed_at, locale.value), count: num(s.backup.last_30_days) }), last.size_bytes != null ? bytes(last.size_bytes) : null]
          .filter(Boolean)
          .join(' · ')
      : t('server.services.backupNone'),
    tone: backup.tone,
    status: t(`server.backupState.${backup.kind}`),
  })
  if (info.value) {
    rows.push({
      key: 'smtp',
      icon: 'mail',
      name: t('server.services.smtp'),
      detail: info.value.console.smtpConfigured ? t('server.services.smtpOn') : t('server.services.smtpOff'),
      tone: info.value.console.smtpConfigured ? 'ok' : 'warning',
      status: info.value.console.smtpConfigured ? t('server.state.configured') : t('server.state.notConfigured'),
    })
  }
  rows.push({
    key: 'outdated',
    icon: 'update',
    name: t('server.services.outdated'),
    detail: s.latest_agent_releases.length ? t('server.services.outdatedDetail', { count: num(s.outdated_agents) }, s.outdated_agents) : t('server.services.noRelease'),
    tone: s.outdated_agents > 0 ? 'warning' : 'ok',
    status: s.outdated_agents > 0 ? t('server.state.toUpdate', { count: num(s.outdated_agents) }) : t('server.state.upToDate'),
  })
  rows.push({
    key: 'metrics',
    icon: 'monitoring',
    name: t('server.services.metrics'),
    detail: s.server.metrics_enabled ? t('server.services.metricsOn') : t('server.services.metricsOff'),
    tone: s.server.metrics_enabled ? 'ok' : 'neutral',
    status: s.server.metrics_enabled ? t('server.state.enabled') : t('server.state.disabled'),
  })
  if (info.value) {
    rows.push({
      key: 'mcp',
      icon: 'hub',
      name: t('server.services.mcp'),
      detail: t('server.services.mcpDetail'),
      tone: 'neutral',
      status: info.value.console.mcpEnabled ? t('server.state.enabled') : t('server.state.disabled'),
    })
    rows.push({
      key: 'billing',
      icon: 'payments',
      name: t('server.services.billing'),
      detail: t('server.services.billingDetail'),
      tone: 'neutral',
      status: info.value.console.billingConfigured ? t('server.state.configured') : t('server.state.notConfigured'),
    })
  }
  return rows
})

function certificateLabel(cert: ReturnType<typeof certificateState>, notAfter: string | null | undefined): string {
  switch (cert.kind) {
    case 'never':
      return t('server.cert.never')
    case 'expired':
      return t('server.cert.expired', { date: formatDate(notAfter, locale.value) })
    case 'expiring':
    case 'valid':
      return t('server.cert.valid', { date: formatDate(notAfter, locale.value), days: num(cert.days ?? 0) })
    default:
      return t('server.state.unknown')
  }
}

const resources = computed(() => {
  const s = status.value
  if (!s) return []
  const db = s.database
  return [
    { key: 'online', label: t('server.resources.online'), value: `${num(s.machines.online)} / ${num(s.machines.total)}`, ratio: share(s.machines.online, s.machines.total) },
    { key: 'pool', label: t('server.resources.pool'), value: `${num(db.pool_open - db.pool_idle)} / ${num(db.pool_max)}`, ratio: share(db.pool_open - db.pool_idle, db.pool_max) },
    {
      key: 'twoFactor',
      label: t('server.resources.twoFactor'),
      value: info.value ? `${num(info.value.accounts.twoFactorUsers)} / ${num(info.value.accounts.users)}` : '—',
      ratio: info.value ? share(info.value.accounts.twoFactorUsers, info.value.accounts.users) : 0,
    },
    {
      key: 'uptodate',
      label: t('server.resources.upToDate'),
      value: `${num(Math.max(0, s.machines.total - s.outdated_agents))} / ${num(s.machines.total)}`,
      ratio: share(s.machines.total - s.outdated_agents, s.machines.total),
    },
  ]
})

const facts = computed(() => {
  const s = status.value
  if (!s) return []
  const a = info.value?.accounts
  return [
    { key: 'organizations', label: t('server.facts.organizations'), value: a ? num(a.organizations) : '—', sub: t('server.facts.organizationsSub', { count: num(s.machines.organizations) }) },
    { key: 'users', label: t('server.facts.users'), value: a ? num(a.users) : '—', sub: a ? t('server.facts.usersSub', { admins: num(a.instanceAdmins), banned: num(a.bannedUsers) }) : '' },
    { key: 'sessions', label: t('server.facts.sessions'), value: a ? num(a.activeSessions) : '—', sub: a ? t('server.facts.sessionsSub', { count: num(a.signInsLast24h) }) : '' },
    { key: 'machines', label: t('server.facts.machines'), value: num(s.machines.total), sub: t('server.facts.machinesSub', { disabled: num(s.machines.disabled), enrolled: num(s.machines.enrolled_last_24h), seen: num(s.machines.seen_last_24h) }) },
    { key: 'activity', label: t('server.facts.activity'), value: num(s.activity.executions_running + s.activity.installs_running), sub: t('server.facts.activitySub', { deployments: num(s.activity.deployments_active), campaigns: num(s.activity.campaigns_running), executions: num(s.activity.executions_last_24h) }) },
    { key: 'storage', label: t('server.facts.storage'), value: bytes(s.storage.package_bytes + s.storage.agent_release_bytes), sub: s.storage.configured ? t('server.facts.storageSub', { packages: num(s.storage.package_files), releases: num(s.storage.agent_release_files), quota: bytes(s.storage.org_quota_bytes) }) : t('server.facts.storageOff') },
  ]
})

const subtitle = computed(() => {
  const s = status.value
  const parts = [info.value?.tls.host, s ? `rmm-server ${s.server.version}` : null, s ? `PostgreSQL ${s.database.server_version.split(' ')[0]}` : null, info.value ? `Node.js ${info.value.console.node.replace(/^v/, '')}` : null]
  return parts.filter(Boolean).join(' · ')
})
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="rmm-page-head" data-test="page-head">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('server.title') }}</h1>
        <p class="m-0 text-(--text-2)" data-test="server-subtitle">{{ subtitle || $t('server.subtitle') }}</p>
      </div>
      <div v-if="isInstanceAdmin" class="flex items-center gap-3">
        <!-- Déclarations de structures hors de France (issue #263) : revue par l'administrateur de l'instance. -->
        <NuxtLink to="/server/onboarding-reviews" class="rmm-btn" data-test="onboarding-reviews-link"><RmmIcon name="fact-check" :size="18" />{{ $t('onboarding.reviews.link') }}</NuxtLink>
        <span v-if="status" class="text-ui text-(--text-3)">{{ $t('server.generatedAt', { date: formatDateTime(status.generated_at, locale) }) }}</span>
        <button type="button" class="rmm-btn" :disabled="state === 'pending'" data-test="refresh" @click="load">
          <RmmIcon name="refresh" :size="18" />{{ $t('server.refresh') }}
        </button>
      </div>
    </div>

    <div v-if="!isInstanceAdmin" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('server.forbidden') }}</div>
    <ErrorState v-else-if="state === 'error'" card :title="$t('server.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
    <div v-else-if="!status" class="rmm-card px-5 py-16 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <p v-if="consoleError" class="m-0 text-ui text-(--warn)" data-test="console-error">{{ $t('server.consoleError') }}</p>

      <div class="grid gap-4 grid-cols-[repeat(auto-fit,minmax(210px,1fr))]">
        <div v-for="k in kpis" :key="k.key" class="rmm-card flex flex-col gap-1.5 px-[22px] py-5" :data-test="`kpi-${k.key}`">
          <span class="text-ui text-(--text-2)">{{ k.label }}</span>
          <span class="rmm-h1">{{ k.value }}</span>
          <span class="text-ui text-(--text-2)">{{ k.sub }}</span>
        </div>
      </div>

      <div class="flex gap-5 flex-wrap items-stretch">
        <section class="rmm-card flex-[2_1_520px] min-w-0 flex flex-col gap-5 p-6" data-test="fleet">
          <div class="flex flex-col gap-0.5">
            <h2 class="rmm-h2">{{ $t('server.fleet.title') }}</h2>
            <span class="text-ui text-(--text-2)">{{ $t('server.fleet.subtitle') }}</span>
          </div>
          <div v-if="!status.machines_by_os.length" class="text-(--text-2)">{{ $t('server.fleet.empty') }}</div>
          <div v-for="row in status.machines_by_os" :key="row.os_family ?? 'unknown'" class="flex flex-col gap-2" data-test="os-row">
            <div class="flex justify-between text-ui">
              <span>{{ osLabel(row.os_family) }}</span>
              <span class="text-(--text-2)">{{ $t('server.fleet.osValue', { online: num(row.online), total: num(row.total) }) }}</span>
            </div>
            <div class="h-1.5 rounded-full bg-(--surface-2) overflow-hidden flex">
              <span class="h-full bg-(--accent)" :style="{ width: `${share(row.online, status.machines.total) * 100}%` }" />
              <span class="h-full bg-(--accent) opacity-30" :style="{ width: `${share(row.total - row.online, status.machines.total) * 100}%` }" />
            </div>
          </div>
          <div class="grid gap-4 grid-cols-[repeat(auto-fit,minmax(150px,1fr))] pt-2 border-t border-(--border)">
            <div v-for="f in facts" :key="f.key" class="flex flex-col gap-0.5 pt-3" :data-test="`fact-${f.key}`">
              <span class="text-small text-(--text-2)">{{ f.label }}</span>
              <span class="font-semibold text-section">{{ f.value }}</span>
              <span class="text-small text-(--text-3)">{{ f.sub }}</span>
            </div>
          </div>
        </section>

        <section class="rmm-card flex-[1_1_300px] min-w-0 flex flex-col gap-[18px] p-6" data-test="resources">
          <h2 class="rmm-h2">{{ $t('server.resources.title') }}</h2>
          <div v-for="r in resources" :key="r.key" class="flex flex-col gap-2">
            <div class="flex justify-between text-ui"><span>{{ r.label }}</span><span class="text-(--text-2)">{{ r.value }}</span></div>
            <div class="h-1.5 rounded-full bg-(--surface-2) overflow-hidden">
              <div class="h-full bg-(--accent) rounded-full" :style="{ width: `${r.ratio * 100}%` }" />
            </div>
          </div>
          <dl class="m-0 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-ui pt-2 border-t border-(--border)">
            <dt class="text-(--text-2) pt-3">{{ $t('server.resources.dbSize') }}</dt><dd class="m-0 pt-3 text-right">{{ bytes(status.database.size_bytes) }}</dd>
            <dt class="text-(--text-2)">{{ $t('server.resources.lastMigration') }}</dt>
            <dd class="m-0 text-right">{{ status.database.last_migration_version ?? '—' }} <span v-if="status.database.last_migration_at" class="text-(--text-3)">· {{ formatDate(status.database.last_migration_at, locale) }}</span></dd>
            <dt class="text-(--text-2)">{{ $t('server.resources.maxFile') }}</dt><dd class="m-0 text-right">{{ bytes(status.storage.max_file_bytes) }}</dd>
            <dt class="text-(--text-2)">{{ $t('server.resources.agentUrl') }}</dt><dd class="m-0 text-right font-mono text-small truncate" :title="status.agent_plane.url ?? ''">{{ status.agent_plane.url ?? '—' }}</dd>
          </dl>
        </section>
      </div>

      <div class="flex gap-5 flex-wrap items-start">
        <section class="rmm-card flex-[1.4_1_460px] min-w-0" data-test="services">
          <div class="px-6 pt-5 pb-3"><h2 class="rmm-h2">{{ $t('server.services.title') }}</h2></div>
          <div v-for="s in services" :key="s.key" class="grid grid-cols-[34px_minmax(0,1fr)_auto] items-center gap-3.5 px-6 py-[13px] border-t border-(--border)" :data-test="`service-${s.key}`" :data-tone="s.tone">
            <span class="size-[34px] rounded-(--radius-sm) bg-(--surface-2) text-(--text-2) grid place-items-center"><RmmIcon :name="s.icon" :size="18" /></span>
            <div class="min-w-0 flex flex-col">
              <span class="font-medium">{{ s.name }}</span>
              <span class="text-ui text-(--text-2) truncate" :title="s.detail">{{ s.detail }}</span>
            </div>
            <span class="rmm-pill whitespace-nowrap" :class="toneClass(s.tone)"><span class="size-1.5 rounded-full bg-current" />{{ s.status }}</span>
          </div>
        </section>

        <section class="rmm-card flex-[1_1_360px] min-w-0" data-test="agent-versions">
          <div class="px-6 pt-5 pb-3 flex flex-col gap-0.5">
            <h2 class="rmm-h2">{{ $t('server.versions.title') }}</h2>
            <span class="text-ui text-(--text-2)">{{ $t('server.versions.subtitle') }}</span>
          </div>
          <div class="grid grid-cols-[minmax(0,1fr)_90px_90px] gap-3 px-6 py-2 border-t border-(--border) text-small font-medium text-(--text-2)">
            <span>{{ $t('server.versions.version') }}</span><span class="text-right">{{ $t('server.versions.machines') }}</span><span class="text-right">{{ $t('server.versions.online') }}</span>
          </div>
          <div v-if="!status.agent_versions.length" class="px-6 py-6 border-t border-(--border) text-(--text-2)">{{ $t('server.fleet.empty') }}</div>
          <div v-for="v in status.agent_versions" :key="v.version" class="grid grid-cols-[minmax(0,1fr)_90px_90px] gap-3 px-6 py-2.5 border-t border-(--border) text-ui" data-test="version-row">
            <span class="font-mono truncate">{{ v.version }}</span><span class="text-right">{{ num(v.total) }}</span><span class="text-right text-(--text-2)">{{ num(v.online) }}</span>
          </div>
          <div class="px-6 pt-4 pb-2 border-t border-(--border) text-small font-medium text-(--text-2)">{{ $t('server.versions.latest') }}</div>
          <div v-if="!status.latest_agent_releases.length" class="px-6 pb-5 text-ui text-(--text-2)">{{ $t('server.services.noRelease') }}</div>
          <div v-for="r in status.latest_agent_releases" :key="`${r.os_family}-${r.arch}`" class="flex justify-between gap-3 px-6 pb-2.5 text-ui" data-test="latest-row">
            <span>{{ osLabel(r.os_family) }} · {{ archLabel(r.arch) }}</span>
            <span><span class="font-mono">{{ r.version }}</span> <span class="text-(--text-3)">· {{ formatDate(r.published_at, locale) }}</span></span>
          </div>
        </section>
      </div>
      <p class="m-0 text-small text-(--text-3)">{{ $t('server.footnote') }}</p>
    </template>
  </div>
</template>
