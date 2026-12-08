<script setup lang="ts">
// Paramètres (maquette §3.10) : sous-navigation « Mon compte » / « Organisation ». « Politiques de
// sécurité » porte la liste d'IP de l'organisation (E19) ; le panneau non livré (rôles) est désactivé ; notifications et intégrations ne le sont pas
// (hors périmètre, écarts E14 et E15). « Facturation » (lot 12, absente de la maquette : écart E21)
// n'apparaît que si le serveur la propose : Stripe configuré ET droit `billing:manage`. « Agents IA »
// (serveur MCP, absent de la maquette) : brancher un agent IA et retirer ses accès, propre au compte.
//
// Au téléphone (sous 640 px, seuil unique du téléphone, arbitrage du 9/12, #125) : `/settings` est une page
// qui liste les sections (`list`), et chaque section a sa page, avec un retour vers cette liste ; le menu
// n'est plus affiché avant chaque formulaire. À partir de 640 px, menu à gauche et section à droite, côte à
// côte (sans retour à la ligne entre 640 et 960 px).
defineProps<{ list?: boolean }>()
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
    <NuxtLink v-if="!list" to="/settings" class="self-start flex items-center gap-1.5 -mb-3 text-(--text-2) no-underline hover:no-underline min-[640px]:hidden" data-test="settings-back">
      <RmmIcon name="arrow-back" :size="18" />{{ $t('settings.title') }}
    </NuxtLink>
    <div class="flex flex-col gap-1.5" :class="list ? '' : 'max-[639.98px]:hidden'">
      <h1 class="rmm-h1">{{ $t('settings.title') }}</h1>
      <p class="m-0 text-(--text-2)">{{ $t('settings.subtitle') }}</p>
    </div>
    <div class="flex gap-6 min-[960px]:gap-10 items-start">
      <nav
        class="flex flex-col gap-6"
        :class="list ? 'w-full' : 'w-[200px] min-[960px]:w-[220px] flex-none sticky top-24 max-[639.98px]:hidden'"
        :aria-label="$t('settings.title')"
        data-test="settings-nav"
      >
        <div v-for="g in groups" :key="g.label" class="flex flex-col gap-0.5" :class="list ? 'rmm-card overflow-hidden gap-0! pt-3' : ''">
          <span class="px-3 pb-1.5 rmm-section-title" :class="list ? 'px-4!' : ''">{{ $t(g.label) }}</span>
          <template v-for="it in g.items" :key="it.key">
            <NuxtLink
              v-if="it.to"
              :to="it.to"
              class="flex items-center gap-2.5 px-3 rounded-(--radius-sm) no-underline hover:no-underline hover:text-(--text)"
              :class="list
                ? 'min-h-[52px] px-4! rounded-none! border-t border-(--border) text-(--text) font-medium hover:bg-(--surface-2)'
                : ['h-9', route.path === it.to ? 'bg-(--surface-2) text-(--text) font-semibold' : 'text-(--text-2) font-medium']"
              :data-test="`settings-section-${it.key}`"
            >
              <RmmIcon :name="it.icon" :size="19" /><span class="flex-1">{{ $t(`settings.nav.${it.key}`) }}</span>
              <RmmIcon v-if="list" name="chevron-right" :size="18" class="text-(--text-3)" />
            </NuxtLink>
            <span
              v-else
              class="flex items-center gap-2.5 px-3 text-(--text-2) font-medium opacity-45 cursor-not-allowed"
              :class="list ? 'min-h-[52px] px-4! border-t border-(--border)' : 'h-9'"
              :title="$t('nav.comingSoon')"
              aria-disabled="true"
            >
              <RmmIcon :name="it.icon" :size="19" />{{ $t(`settings.nav.${it.key}`) }}
            </span>
          </template>
        </div>
      </nav>
      <div v-if="!list" class="flex-1 min-w-0 max-w-form flex flex-col gap-5">
        <slot />
      </div>
    </div>
  </div>
</template>
