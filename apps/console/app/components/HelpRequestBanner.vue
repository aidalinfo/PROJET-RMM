<script setup lang="ts">
// Demande d'aide de l'utilisateur de l'appareil (lot 13, ADR 0020) : bandeau de la fiche, « Demande
// d'aide il y a N min », origine et message de l'utilisateur. « Prendre la main » mène à l'onglet Bureau
// (même règle que le bouton de l'en-tête) : l'ouverture de la session clôt la demande côté serveur.
// « Clore » (capacité `remote_control`) la clôt sans session. Rien sans demande ouverte.
import type { Schemas } from '@rmm/api-client'

import { apiErrorCode, apiErrorKey } from '~/utils/api-errors'
import { formatDateTime, formatRelative } from '~/utils/parc-format'

/** Rafraîchissement de « il y a N min ». */
const TICK_MS = 30_000

const props = defineProps<{ machine: Schemas['MachineDto']; remoteBlocker: string | null }>()
const emit = defineEmits<{ closed: [] }>()

const { t, locale } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can } = useRmmMe()

const request = computed(() => props.machine.help_request ?? null)
const now = ref(new Date())
let timer: ReturnType<typeof setInterval> | undefined
onMounted(() => {
  timer = setInterval(() => (now.value = new Date()), TICK_MS)
})
onBeforeUnmount(() => clearInterval(timer))
const ago = computed(() => (request.value ? formatRelative(request.value.requested_at, locale.value, now.value) : ''))

const pending = ref(false)
async function close() {
  pending.value = true
  try {
    const { error } = await api.POST('/machines/{id}/help-request/close', { params: { path: { id: props.machine.id } } })
    if (!error) {
      emit('closed')
      toast.add({ title: t('devices.help.closed'), icon: 'i-material-symbols-check-circle-outline-rounded' })
    } else if (apiErrorCode(error) === 'not_found') {
      // Déjà close (par un autre technicien ou par une prise en main) : on relit la fiche.
      emit('closed')
      toast.add({ title: t('devices.help.alreadyClosed') })
    } else {
      toast.add({ title: t(apiErrorKey(error)), color: 'error' })
    }
  } catch (e) {
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <div v-if="request" role="status" class="flex items-start gap-3 flex-wrap px-3.5 py-3 rounded-(--radius-sm) bg-(--accent-soft) text-ui" data-test="help-banner">
    <RmmIcon name="help" :size="20" class="text-(--accent-strong) mt-0.5" />
    <div class="flex-1 min-w-[220px] flex flex-col gap-1">
      <span class="font-semibold" :title="formatDateTime(request.requested_at, locale)" data-test="help-age">{{ $t('devices.help.banner', { ago }) }}</span>
      <span class="text-(--text-2)">{{ $t(`devices.help.origin.${request.origin}`) }}</span>
      <p v-if="request.message" class="m-0 whitespace-pre-line break-words" data-test="help-message">
        <span class="text-(--text-2)">{{ $t('devices.help.message') }} · </span>{{ request.message }}
      </p>
    </div>
    <div class="flex gap-2 flex-wrap">
      <NuxtLink
        v-if="remoteBlocker === null"
        :to="`/devices/${machine.id}/desktop`"
        class="rmm-btn rmm-btn--primary h-8! no-underline hover:no-underline"
        :title="$t('devices.help.takeHint')"
        data-test="help-take"
      >
        <RmmIcon name="screen-share" :size="18" />{{ $t('devices.help.take') }}
      </NuxtLink>
      <button v-if="can('remote_control')" type="button" class="rmm-btn h-8!" :disabled="pending" data-test="help-close" @click="close">
        {{ $t('devices.help.close') }}
      </button>
    </div>
  </div>
</template>
