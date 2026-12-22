<script setup lang="ts">
// Sélecteur d'organisation (ajout à la maquette, écart E1) : une organisation = un client, unité de
// cloisonnement (CDC §7.5). Placé en tête de la barre latérale, dans son style.
const { t } = useI18n()
const toast = useToast()
const { organizations, activeOrganization, activeOrganizationId, role, isInstanceAdmin, switchOrganization } = useConsole()
const creating = ref(false)
// Onboarding d'une structure (issue #253) : proposé à tout compte quand l'instance l'a configuré.
const onboardingEnabled = useState<boolean>('rmm-onboarding-enabled', () => false)
onMounted(async () => {
  try {
    onboardingEnabled.value = (await $fetch<{ enabled: boolean }>('/api/console/onboarding')).enabled
  } catch {
    onboardingEnabled.value = false
  }
})

const items = computed(() => {
  const list = (organizations.value.data ?? []).map((o) => ({
    label: o.name,
    icon: o.id === activeOrganizationId.value ? 'i-material-symbols-check-rounded' : undefined,
    onSelect: async () => {
      if (o.id === activeOrganizationId.value) return
      await switchOrganization(o.id)
      toast.add({ title: t('org.switched', { name: o.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
      await refreshNuxtData()
    },
  }))
  const groups: { label: string; icon?: string; onSelect: () => void | Promise<void> }[][] = [list]
  const actions: { label: string; icon?: string; onSelect: () => void | Promise<void> }[] = []
  if (onboardingEnabled.value) actions.push({ label: t('org.onboard'), icon: 'i-material-symbols-add-rounded', onSelect: () => { void navigateTo('/onboarding') } })
  if (isInstanceAdmin.value) actions.push({ label: t('org.create.action'), icon: 'i-material-symbols-add-rounded', onSelect: () => { creating.value = true } })
  if (actions.length) groups.push(actions)
  return groups
})
</script>

<template>
  <div>
    <UDropdownMenu :items="items" :content="{ align: 'start' }" :ui="{ content: 'w-(--reka-dropdown-menu-trigger-width) min-w-56' }">
      <button
        type="button"
        class="w-full flex items-center gap-2.5 min-h-12 px-2.5 py-2 rounded-(--radius-sm) border border-(--side-active) bg-transparent text-left cursor-pointer text-(--side-text) hover:bg-(--side-active)"
        :aria-label="$t('org.switch')"
      >
        <span class="size-8 shrink-0 grid place-items-center rounded-(--radius-sm) bg-(--side-active) text-(--side-text) font-semibold text-ui">
          {{ initials(activeOrganization.data?.name) }}
        </span>
        <span class="flex-1 min-w-0 flex flex-col leading-[1.25]">
          <!-- Sans organisation, le libellé passe à la ligne : la colonne est trop étroite pour lui. -->
          <span class="font-semibold text-ui" :class="{ truncate: activeOrganization.data }" data-test="org-switcher-name">{{ activeOrganization.data?.name ?? $t('org.none') }}</span>
          <span class="text-small text-(--side-text-2) truncate">{{ role ? $t(`roles.${role}`) : $t('org.noRole') }}</span>
        </span>
        <RmmIcon name="unfold-more" :size="18" class="text-(--side-text-2)" />
      </button>
    </UDropdownMenu>
    <OrgCreateModal v-model:open="creating" />
  </div>
</template>
