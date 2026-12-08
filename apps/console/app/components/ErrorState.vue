<script setup lang="ts">
// État d'erreur d'un chargement (recette design #125, point 10) : icône d'alerte, titre court, détail
// facultatif, puis le bouton « Réessayer » en dessous. Il se distingue ainsi d'un état vide (texte seul).
// Le détail générique (« Une erreur est survenue. Réessayez. ») n'ajoute rien au titre et doublerait le
// bouton : il n'est pas affiché. `card` : bloc autonome dans une carte ; `compact` : dans une carte de
// réglages, ou dans le flux d'une page sous ce qui est déjà affiché (marges réduites). `retryLabel` :
// autre verbe que « Réessayer » (« Reprendre » un suivi en direct).
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'

const props = defineProps<{ title: string; detail?: string | null; card?: boolean; compact?: boolean; retryLabel?: string }>()
const emit = defineEmits<{ retry: [] }>()
const { t } = useI18n()

/** Messages génériques qui ne disent rien de plus que le titre et finissent par « Réessayez ». */
const GENERIC_KEYS = ['parc.errors.generic', 'errors.generic']

const shownDetail = computed(() => {
  const detail = props.detail?.trim()
  if (!detail || detail === props.title.trim()) return null
  return GENERIC_KEYS.some((key) => t(key) === detail) ? null : detail
})
</script>

<template>
  <div
    role="alert"
    class="flex flex-col items-center gap-3 px-5 text-center"
    :class="[card ? 'rmm-card' : '', compact ? 'py-8' : 'py-14']"
    data-error-state
  >
    <span class="size-10 grid place-items-center rounded-full bg-(--err-soft) text-(--err)" data-test="error-icon">
      <RmmIcon name="error" :size="22" />
    </span>
    <div class="flex flex-col gap-1 max-w-[480px]">
      <p class="m-0 font-semibold text-(--text)" data-test="error-title">{{ title }}</p>
      <p v-if="shownDetail" class="m-0 text-ui text-(--text-2)" data-test="error-detail">{{ shownDetail }}</p>
    </div>
    <button type="button" class="rmm-btn" data-test="error-retry" @click="emit('retry')">{{ props.retryLabel || t('common.retry') }}</button>
  </div>
</template>
