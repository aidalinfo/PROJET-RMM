<script setup lang="ts">
// Coque de l'application (maquette §2) : barre latérale sombre de 248 px, en-tête collant de 64 px.
// Sous 960 px (version téléphone, brandbook v0.3, #125) : la barre devient un tiroir (`SidebarDrawer`)
// ouvert par le bouton « Menu » de l'en-tête, dont les boutons passent à 44 px ; marges réduites à 16 px.
// « Événements » mène au journal d'audit (`/audit`, maquette §3.7) ; « Serveur » (`/server`, lot 11) n'est
// affiché qu'à l'administrateur de l'instance ; la recherche (⌘K) et les notifications ne sont pas livrées
// (écarts E14, E29, docs/console).
// « Actions des agents IA » (MCP v2) : visible avec la capacité `run_commands`, avec le compteur des
// demandes en attente de la personne dans l'organisation active.
// « Appareils » : compteur des appareils dont l'utilisateur demande de l'aide (lot 13).
import type { SidebarNavEntry } from '~/components/SidebarNav.vue'
import { ACTIVE_ORGANIZATION } from '~/composables/useCapabilities'

const { t, locale, locales, setLocale } = useI18n()
const colorMode = useColorMode()
const route = useRoute()
const crumbs = useBreadcrumbs()
const { user, role, refreshRole, activeOrganizationId, isInstanceAdmin, signOut } = useConsole()
// Capacités des composants (`useCapabilities`) rechargées quand l'organisation active devient connue ou change.
provide(ACTIVE_ORGANIZATION, activeOrganizationId)

await refreshRole()
watch(activeOrganizationId, () => refreshRole())

const { can } = useRmmMe()
const pendingAiActions = watchPendingAiActions()
const helpRequests = watchHelpRequests()

interface NavItem {
  key: string
  icon: string
  to?: string
  /** Autres rubriques rattachées à l'entrée (ex. /scripts sous « Scripts »). */
  also?: string[]
  /** Sous-entrées affichées sous l'entrée quand sa rubrique est ouverte (ex. « Paquets »). */
  children?: { key: string; to: string }[]
  /** Réservée à l'administrateur de l'instance (absente pour les autres). */
  instanceAdmin?: boolean
}

const nav: NavItem[] = [
  { key: 'devices', icon: 'devices', to: '/devices' },
  { key: 'events', icon: 'history', to: '/audit', also: ['/terminal-recordings'] },
  { key: 'executions', icon: 'code', to: '/executions', also: ['/scripts'] },
  { key: 'aiActions', icon: 'smart-toy', to: '/ai-actions' },
  { key: 'eventLogs', icon: 'receipt-long', to: '/event-logs' },
  { key: 'packages', icon: 'deployed-code', to: '/packages', also: ['/deployments', '/maintenance-windows', '/agent-updates'], children: [
    { key: 'deployments', to: '/deployments' },
    { key: 'maintenance', to: '/maintenance-windows' },
    { key: 'agentUpdates', to: '/agent-updates' },
  ] },
  { key: 'users', icon: 'group', to: '/users' },
  { key: 'server', icon: 'dns', to: '/server', instanceAdmin: true },
  { key: 'settings', icon: 'settings', to: '/settings/profile' },
  { key: 'help', icon: 'help', to: '/help' },
]

function isActive(item: NavItem): boolean {
  if (!item.to) return false
  // Un groupe choisi dans « Groupes d'appareils » est l'entrée active, pas « Appareils » (maquette).
  if (item.key === 'devices' && route.path === '/devices' && route.query.group) return false
  return [item.to, ...(item.also ?? [])].some((to) => {
    const base = to.split('/').slice(0, 2).join('/')
    return route.path === base || route.path.startsWith(`${base}/`)
  })
}

// Entrées passées à `SidebarNav` avec leur état actif (le composant ne lit pas la route).
const navEntries = computed<SidebarNavEntry[]>(() =>
  nav
    .filter((item) => !item.instanceAdmin || isInstanceAdmin.value)
    .filter((item) => item.key !== 'aiActions' || can('run_commands'))
    .map((item) => {
      const active = isActive(item)
      const count = pendingAiActions.count.value
      const asking = helpRequests.count.value
      const badge = item.key === 'aiActions'
        ? { count, label: t('nav.aiActionsBadge', count) }
        : item.key === 'devices'
          ? { count: asking, label: t('nav.devicesBadge', asking) }
          : undefined
      return {
        key: item.key,
        icon: item.icon,
        to: item.to,
        active,
        badge,
        children: item.children?.map((child) => ({ ...child, active: route.path.startsWith(child.to) })),
      }
    }),
)

// Tiroir de la version téléphone, refermé à chaque changement de page.
const menuOpen = ref(false)
watch(() => route.fullPath, () => { menuOpen.value = false })

const isDark = computed(() => colorMode.value === 'dark')
function toggleTheme() {
  colorMode.preference = isDark.value ? 'light' : 'dark'
}

const languageItems = computed(() =>
  (locales.value as { code: 'fr' | 'en'; name?: string }[]).map((l) => ({
    label: l.name ?? l.code,
    icon: l.code === locale.value ? 'i-material-symbols-check-rounded' : undefined,
    onSelect: () => setLocale(l.code),
  })),
)

// Version de la console (package.json), affichée sous le profil pour savoir d'un coup d'œil ce qui tourne.
const version = useRuntimeConfig().public.appVersion

useHead({ titleTemplate: (title) => (title ? `${title} · ${t('app.name')}` : t('app.name')) })
</script>

<template>
  <div class="flex min-h-screen bg-(--bg) text-(--text)">
    <SidebarDrawer v-model:open="menuOpen">
      <div class="px-2 py-0.5"><AppLogo size="sm" inverted /></div>
      <OrgSwitcher />
      <SidebarNav :items="navEntries" />
      <SidebarGroups />
      <div class="mt-auto px-2 font-mono text-caption text-(--side-text-2)" data-test="app-version">{{ $t('app.version', { version }) }}</div>
      <div class="-mt-4 flex items-center gap-2.5 pt-3 pb-1 px-2 border-t border-(--side-border)">
        <div class="size-[34px] flex-none rounded-full bg-(--accent-soft) text-(--accent-strong) grid place-items-center font-semibold text-ui">{{ initials(user?.name) }}</div>
        <NuxtLink to="/settings/profile" class="flex-1 min-w-0 flex flex-col leading-[1.25] text-(--side-text) no-underline hover:no-underline" :title="$t('nav.profile')">
          <span class="font-semibold text-ui truncate">{{ user?.name }}</span>
          <span class="text-small text-(--side-text-2) truncate">{{ role ? $t(`roles.${role}`) : user?.email }}</span>
        </NuxtLink>
        <button type="button" class="size-[44px] min-[960px]:size-[38px] flex-none grid place-items-center rounded-(--radius-sm) bg-transparent text-(--side-text-2) cursor-pointer hover:bg-(--side-active) hover:text-(--side-text)" :title="$t('nav.signOut')" :aria-label="$t('nav.signOut')" data-test="sign-out" @click="signOut">
          <RmmIcon name="logout" :size="19" />
        </button>
      </div>
    </SidebarDrawer>

    <main class="flex-1 min-w-0 flex flex-col">
      <header class="sticky top-0 z-5 h-16 flex-none flex items-center gap-3 px-4 min-[960px]:gap-5 min-[960px]:px-10 bg-(--bg) border-b border-(--border)">
        <button
          type="button"
          class="h-[44px] -ml-1 px-2.5 flex-none flex items-center gap-2 rounded-(--radius-sm) bg-transparent text-(--text) font-medium cursor-pointer hover:bg-(--surface-2) min-[960px]:hidden"
          aria-controls="app-sidebar"
          :aria-expanded="menuOpen"
          data-test="menu-toggle"
          @click="menuOpen = true"
        >
          <RmmIcon name="menu" />
          <span>{{ $t('nav.menu') }}</span>
        </button>
        <div class="flex items-center gap-1.5 flex-1 min-w-0">
          <span v-for="(c, i) in crumbs" :key="i" class="flex items-center gap-1.5 min-w-0" :class="i < crumbs.length - 1 ? 'max-[639px]:hidden' : ''">
            <!-- Au téléphone, seul le dernier niveau du fil d'Ariane reste affiché. -->
            <RmmIcon v-if="i > 0" name="chevron-right" :size="16" class="text-(--text-3) max-[639px]:hidden" />
            <span class="truncate" :class="i === crumbs.length - 1 ? 'text-(--text) font-semibold' : 'text-(--text-2)'">{{ $t(c) }}</span>
          </span>
        </div>
        <div class="flex-none flex gap-1">
          <UDropdownMenu :items="languageItems">
            <button type="button" class="h-[44px] min-[960px]:h-[38px] px-2.5 flex items-center gap-1.5 rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2) hover:text-(--text)" :title="$t('header.language')">
              <RmmIcon name="translate" />
              <span class="font-mono text-small uppercase">{{ locale }}</span>
            </button>
          </UDropdownMenu>
          <button type="button" class="size-[44px] min-[960px]:size-[38px] grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2) hover:text-(--text)" :title="$t('header.theme')" :aria-label="$t('header.theme')" @click="toggleTheme">
            <RmmIcon :name="isDark ? 'light-mode' : 'dark-mode'" />
          </button>
        </div>
      </header>
      <div class="w-full max-w-page mx-auto px-4 pt-6 pb-12 min-[960px]:px-10 min-[960px]:pt-8 min-[960px]:pb-[72px]">
        <slot />
      </div>
    </main>
  </div>
</template>
