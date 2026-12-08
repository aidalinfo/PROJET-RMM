<script setup lang="ts">
// Pastille « Demande d'aide » d'un appareil dans la liste (lot 13) ; l'infobulle dit depuis quand.
import { formatRelative } from '~/utils/parc-format'

const props = defineProps<{ requestedAt: string }>()
const { locale } = useI18n()
const ago = computed(() => formatRelative(props.requestedAt, locale.value))
</script>

<template>
  <span
    class="inline-flex items-center gap-1 h-[22px] px-2 rounded-full bg-(--accent-soft) text-(--accent-strong) text-small font-semibold whitespace-nowrap"
    :title="$t('devices.help.badgeTitle', { ago })"
    :aria-label="$t('devices.help.badgeTitle', { ago })"
    data-test="help-badge"
  >
    <RmmIcon name="help" :size="14" />{{ $t('devices.help.badge') }}
  </span>
</template>
