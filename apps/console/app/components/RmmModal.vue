<script setup lang="ts">
// Boîte de dialogue de la maquette : icône sur pastille, titre, description, champs, pied avec note,
// « Annuler » et action principale (rouge si destructive, atténuée tant qu'elle est indisponible).
const open = defineModel<boolean>('open', { default: false })
const props = withDefaults(
  defineProps<{
    icon?: string
    title: string
    description?: string
    primaryLabel: string
    primaryDisabled?: boolean
    danger?: boolean
    footNote?: string
    width?: '460px' | '480px' | '500px' | '520px' | '560px' | '580px'
    hideCancel?: boolean
  }>(),
  { width: '560px' },
)
const emit = defineEmits<{ primary: [] }>()

// Largeurs des boîtes de la maquette (classes littérales pour Tailwind).
const WIDTHS = {
  '460px': 'sm:max-w-[460px]',
  '480px': 'sm:max-w-[480px]',
  '500px': 'sm:max-w-[500px]',
  '520px': 'sm:max-w-[520px]',
  '560px': 'sm:max-w-[560px]',
  '580px': 'sm:max-w-[580px]',
} as const
const contentClass = computed(() => `${WIDTHS[props.width]} rounded-(--radius) bg-(--surface) ring-0 border border-(--border) divide-y-0`)
</script>

<template>
  <UModal v-model:open="open" :ui="{ content: contentClass }">
    <template #content>
      <div class="flex flex-col max-h-[calc(100vh-48px)]">
        <div class="flex items-start gap-3.5 px-6 pt-[22px] pb-1">
          <span v-if="icon" class="size-10 shrink-0 grid place-items-center rounded-(--radius-sm)" :class="danger ? 'bg-(--err-soft) text-(--err)' : 'bg-(--accent-soft) text-(--accent-strong)'">
            <RmmIcon :name="icon" :size="22" />
          </span>
          <div class="flex-1 min-w-0 flex flex-col gap-1">
            <h2 class="rmm-h2 text-section! leading-[1.2]">{{ title }}</h2>
            <p v-if="description" class="m-0 text-ui text-(--text-2)">{{ description }}</p>
          </div>
          <button type="button" class="size-8 shrink-0 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" :title="$t('common.close')" @click="open = false">
            <RmmIcon name="close" />
          </button>
        </div>
        <form class="flex-1 overflow-y-auto px-6 pt-4 pb-[22px] flex flex-col gap-[18px]" @submit.prevent="emit('primary')">
          <slot />
          <button type="submit" class="hidden" :disabled="primaryDisabled" />
        </form>
        <div class="flex justify-between items-center gap-3 px-6 py-4 border-t border-(--border) flex-wrap">
          <span class="text-small text-(--text-3)">{{ footNote }}</span>
          <div class="flex gap-2 ml-auto">
            <button v-if="!hideCancel" type="button" class="rmm-btn" @click="open = false">{{ $t('common.cancel') }}</button>
            <button type="button" class="rmm-btn" :class="danger ? 'rmm-btn--danger' : 'rmm-btn--primary'" :disabled="primaryDisabled" @click="emit('primary')">{{ primaryLabel }}</button>
          </div>
        </div>
      </div>
    </template>
  </UModal>
</template>
