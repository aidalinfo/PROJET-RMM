<script setup lang="ts">
// Paramètres (maquette §3.10) : sous-navigation « Mon compte » / « Organisation ». « Politiques de
// sécurité » porte la liste d'IP de l'organisation (E19) ; le panneau non livré (rôles) est désactivé ; notifications et intégrations ne le sont pas
// (hors périmètre, écarts E14 et E15). « Facturation » (lot 12, absente de la maquette : écart E21)
// n'apparaît que si le serveur la propose : Stripe configuré ET droit `billing:manage`. « Agents IA »
// (serveur MCP, absent de la maquette) : brancher un agent IA et retirer ses accès, propre au compte.
const route = useRoute()
const { state: billingState } = useBilling()

const groups = computed(() => [
  {
    label: 'settings.groups.account',
    items: [
      { key: 'profile', icon: 'person', to: '/settings/profile' },
      { key: 'security', icon: 'shield-lock', to: '/settings/security' },
      { key: 'aiAgents', icon: 'hub', to: '/settings/ai-agents' },
    ],
  },
  {
    label: 'settings.groups.organization',
    items: [
      { key: 'organization', icon: 'corporate-fare', to: '/settings/organization' },
      { key: 'policies', icon: 'shield-lock', to: '/settings/policies' },
      ...(billingState.value === 'available' ? [{ key: 'billing', icon: 'payments', to: '/settings/billing' }] : []),
      { key: 'roles', icon: 'group', to: null },
    ],
  },
])
</script>

<template>
  <div class="flex flex-col gap-7">
    <div class="flex flex-col gap-1.5">
      <h1 class="rmm-h1">{{ $t('settings.title') }}</h1>
      <p class="m-0 text-(--text-2)">{{ $t('settings.subtitle') }}</p>
    </div>
    <div class="flex gap-10 items-start flex-wrap">
      <nav class="w-[220px] flex-none sticky top-24 flex flex-col gap-6" :aria-label="$t('settings.title')">
        <div v-for="g in groups" :key="g.label" class="flex flex-col gap-0.5">
          <span class="px-3 pb-1.5 rmm-section-title">{{ $t(g.label) }}</span>
          <template v-for="it in g.items" :key="it.key">
            <NuxtLink
              v-if="it.to"
              :to="it.to"
              class="flex items-center gap-2.5 h-9 px-3 rounded-(--radius-sm) no-underline hover:no-underline hover:text-(--text)"
              :class="route.path === it.to ? 'bg-(--surface-2) text-(--text) font-semibold' : 'text-(--text-2) font-medium'"
            >
              <RmmIcon :name="it.icon" :size="19" />{{ $t(`settings.nav.${it.key}`) }}
            </NuxtLink>
            <span v-else class="flex items-center gap-2.5 h-9 px-3 text-(--text-2) font-medium opacity-45 cursor-not-allowed" :title="$t('nav.comingSoon')" aria-disabled="true">
              <RmmIcon :name="it.icon" :size="19" />{{ $t(`settings.nav.${it.key}`) }}
            </span>
          </template>
        </div>
      </nav>
      <div class="flex-[1_1_560px] min-w-0 max-w-[860px] flex flex-col gap-5">
        <slot />
      </div>
    </div>
  </div>
</template>
