<script setup lang="ts">
// Coque de l'application (maquette §2) : barre latérale sombre de 248 px, en-tête collant de 64 px.
// « Événements » mène au journal d'audit (`/audit`, maquette §3.7) ; l'entrée « Serveur » (lot 11) reste
// désactivée ; la recherche (⌘K) et les notifications ne sont pas livrées (écarts E14, E29, docs/console).
const { t, locale, locales, setLocale } = useI18n()
const colorMode = useColorMode()
const route = useRoute()
const crumbs = useBreadcrumbs()
const { user, role, refreshRole, activeOrganizationId, signOut } = useConsole()

await refreshRole()
watch(activeOrganizationId, () => refreshRole())

interface NavItem {
  key: string
  icon: string
  to?: string
  /** Autres rubriques rattachées à l'entrée (ex. /scripts sous « Scripts »). */
  also?: string[]
  /** Sous-entrées affichées sous l'entrée quand sa rubrique est ouverte (ex. « Paquets »). */
  children?: { key: string; to: string }[]
}

const nav: NavItem[] = [
  { key: 'devices', icon: 'devices', to: '/devices' },
  { key: 'events', icon: 'history', to: '/audit' },
  { key: 'executions', icon: 'code', to: '/executions', also: ['/scripts'] },
  { key: 'eventLogs', icon: 'receipt-long', to: '/event-logs' },
  { key: 'packages', icon: 'deployed-code', to: '/packages', also: ['/deployments', '/maintenance-windows'], children: [
    { key: 'deployments', to: '/deployments' },
    { key: 'maintenance', to: '/maintenance-windows' },
  ] },
  { key: 'users', icon: 'group', to: '/users' },
  { key: 'server', icon: 'dns' },
  { key: 'settings', icon: 'settings', to: '/settings/profile' },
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

useHead({ titleTemplate: (title) => (title ? `${title} · ${t('app.name')}` : t('app.name')) })
</script>

<template>
  <div class="flex min-h-screen bg-(--bg) text-(--text)">
    <aside class="w-[248px] flex-none sticky top-0 h-screen flex flex-col gap-6 px-3.5 py-5 bg-(--side-bg) text-(--side-text) border-r border-(--side-border) overflow-y-auto">
      <div class="px-2 py-0.5"><AppLogo size="sm" inverted /></div>
      <OrgSwitcher />
      <nav class="flex flex-col gap-0.5" :aria-label="$t('nav.label')">
        <template v-for="item in nav" :key="item.key">
          <NuxtLink
            v-if="item.to"
            :to="item.to"
            class="flex items-center gap-3 h-10 px-3 rounded-(--radius-sm) no-underline hover:no-underline hover:text-(--side-text)"
            :class="isActive(item) ? 'bg-(--side-active) text-(--side-active-text) font-semibold' : 'text-(--side-text-2) font-medium'"
          >
            <RmmIcon :name="item.icon" />
            <span class="flex-1">{{ $t(`nav.${item.key}`) }}</span>
          </NuxtLink>
          <template v-if="item.to && item.children && isActive(item)">
            <NuxtLink
              v-for="child in item.children"
              :key="child.key"
              :to="child.to"
              class="flex items-center h-8 pl-11 pr-3 rounded-(--radius-sm) text-[13px] no-underline hover:no-underline hover:text-(--side-text)"
              :class="route.path.startsWith(child.to) ? 'text-(--side-active-text) font-semibold' : 'text-(--side-text-2) font-medium'"
              :data-test="`nav-${child.key}`"
            >
              {{ $t(`nav.${child.key}`) }}
            </NuxtLink>
          </template>
          <span
            v-else
            class="flex items-center gap-3 h-10 px-3 rounded-(--radius-sm) text-(--side-text-2) font-medium opacity-45 cursor-not-allowed"
            :title="$t('nav.comingSoon')"
            aria-disabled="true"
          >
            <RmmIcon :name="item.icon" />
            <span class="flex-1">{{ $t(`nav.${item.key}`) }}</span>
            <span class="text-[10px] uppercase tracking-[0.06em]">{{ $t('nav.soon') }}</span>
          </span>
        </template>
      </nav>
      <SidebarGroups />
      <div class="mt-auto flex items-center gap-2.5 pt-3 pb-1 px-2 border-t border-(--side-border)">
        <div class="size-[34px] flex-none rounded-full bg-(--accent-soft) text-(--accent) grid place-items-center font-semibold text-[13px]">{{ initials(user?.name) }}</div>
        <NuxtLink to="/settings/profile" class="flex-1 min-w-0 flex flex-col leading-[1.25] text-(--side-text) no-underline hover:no-underline" :title="$t('nav.profile')">
          <span class="font-semibold text-[13px] truncate">{{ user?.name }}</span>
          <span class="text-xs text-(--side-text-2) truncate">{{ role ? $t(`roles.${role}`) : user?.email }}</span>
        </NuxtLink>
        <button type="button" class="size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--side-text-2) cursor-pointer hover:bg-(--side-active) hover:text-(--side-text)" :title="$t('nav.signOut')" @click="signOut">
          <RmmIcon name="logout" :size="19" />
        </button>
      </div>
    </aside>

    <main class="flex-1 min-w-0 flex flex-col">
      <header class="sticky top-0 z-5 h-16 flex-none flex items-center gap-5 px-10 bg-(--bg) border-b border-(--border)">
        <div class="flex items-center gap-1.5 flex-1 min-w-0">
          <span v-for="(c, i) in crumbs" :key="i" class="flex items-center gap-1.5 min-w-0">
            <RmmIcon v-if="i > 0" name="chevron-right" :size="16" class="text-(--text-3)" />
            <span class="truncate" :class="i === crumbs.length - 1 ? 'text-(--text) font-semibold' : 'text-(--text-2)'">{{ $t(c) }}</span>
          </span>
        </div>
        <div class="flex gap-1">
          <UDropdownMenu :items="languageItems">
            <button type="button" class="h-[38px] px-2.5 flex items-center gap-1.5 rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2) hover:text-(--text)" :title="$t('header.language')">
              <RmmIcon name="translate" />
              <span class="font-mono text-xs uppercase">{{ locale }}</span>
            </button>
          </UDropdownMenu>
          <button type="button" class="size-[38px] grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2) hover:text-(--text)" :title="$t('header.theme')" @click="toggleTheme">
            <RmmIcon :name="isDark ? 'light-mode' : 'dark-mode'" />
          </button>
        </div>
      </header>
      <div class="w-full max-w-[1360px] mx-auto px-10 pt-8 pb-[72px]">
        <slot />
      </div>
    </main>
  </div>
</template>
