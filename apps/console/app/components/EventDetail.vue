<script setup lang="ts">
// Détail d'un événement Windows : champs d'origine, message et XML brut. Tiroir latéral droit de la
// maquette (« Fiche utilisateur »), à la même place et dans le même style. Un événement réduit (#104)
// le dit, sans niveau ni ID inventés, et sans date quand elle est illisible.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import EventLevelPill from '~/components/EventLevelPill.vue'
import EventReducedPill from '~/components/EventReducedPill.vue'
import RmmIcon from '~/components/RmmIcon.vue'
import type { EventRecord } from '~/utils/event-log-query'

const props = defineProps<{ record: EventRecord }>()
const emit = defineEmits<{ close: [] }>()
const { t, locale } = useI18n()

const dateFmt = computed(() => new Intl.DateTimeFormat(locale.value === 'en' ? 'en-GB' : 'fr-FR', { dateStyle: 'full', timeStyle: 'medium' }))
const heading = computed(() =>
  props.record.reduced
    ? t('events.detail.headingReduced', { recordId: props.record.record_id })
    : t('events.detail.heading', { id: props.record.event_id, provider: props.record.provider }),
)
const fields = computed(() => {
  const r = props.record
  return [
    ['log', r.log],
    ['provider', r.provider],
    ['eventId', r.reduced ? '—' : String(r.event_id)],
    ['recordId', String(r.record_id)],
    ['computer', r.computer],
    ['user', r.user_sid ?? '—'],
    ['task', r.task ?? '—'],
    ['keywords', r.keywords ?? '—'],
  ] as const
})

async function copyXml() {
  await navigator.clipboard?.writeText(props.record.raw_xml)
}
</script>

<template>
  <div class="fixed inset-0 z-40 bg-[oklch(0_0_0/.25)]" @click="emit('close')" />
  <aside class="fixed top-0 right-0 bottom-0 z-41 w-[560px] max-w-screen flex flex-col bg-(--surface) border-l border-(--border) shadow-[-20px_0_60px_oklch(0_0_0/.15)]" :aria-label="t('events.detail.title')" data-test="event-detail">
    <div class="flex items-start gap-3 px-6 pt-5 pb-4 border-b border-(--border)">
      <div class="flex-1 min-w-0 flex flex-col gap-1.5">
        <h2 class="rmm-h2 text-[19px]!">{{ heading }}</h2>
        <div class="flex items-center gap-2 text-[13px] text-(--text-2)">
          <EventReducedPill v-if="record.reduced" />
          <EventLevelPill v-else :level="record.level" />
          <span v-if="record.time_unknown" class="italic" data-test="detail-unknown-time">{{ t('events.unknownTime') }}</span>
          <span v-else>{{ dateFmt.format(new Date(record.time_created)) }}</span>
        </div>
      </div>
      <button type="button" class="size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" :title="t('common.close')" @click="emit('close')">
        <RmmIcon name="close" />
      </button>
    </div>
    <div class="flex-1 overflow-y-auto px-6 py-5 flex flex-col gap-5">
      <p v-if="record.reduced" class="m-0 flex items-start gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--surface-2) text-[13px] leading-[1.55]" role="note" data-test="event-reduced-note">
        <RmmIcon name="info" :size="18" class="text-(--text-2)" /><span>{{ t('events.reduced.hint') }}</span>
      </p>
      <section class="flex flex-col gap-2">
        <span class="rmm-section-title">{{ t('events.detail.message') }}</span>
        <p class="m-0 whitespace-pre-wrap text-[13px] leading-[1.55]" data-test="event-message">{{ record.message ?? t('events.detail.noMessage') }}</p>
      </section>
      <section class="grid grid-cols-[140px_minmax(0,1fr)] gap-x-4 gap-y-2 text-[13px]">
        <template v-for="[key, value] in fields" :key="key">
          <span class="text-(--text-2)">{{ t(`events.detail.fields.${key}`) }}</span>
          <span class="font-mono break-all">{{ value }}</span>
        </template>
      </section>
      <section class="flex flex-col gap-2">
        <div class="flex items-center gap-2">
          <span class="rmm-section-title flex-1">{{ t('events.detail.xml') }}</span>
          <button type="button" class="rmm-btn rmm-btn--ghost h-8!" @click="copyXml"><RmmIcon name="content-copy" :size="16" />{{ t('events.detail.copyXml') }}</button>
        </div>
        <pre class="m-0 max-h-[360px] overflow-auto px-4 py-3 rounded-(--radius-sm) bg-(--term-bg) text-[oklch(0.9_0.01_260)] font-mono text-xs leading-[1.6] whitespace-pre-wrap break-all" data-test="event-xml">{{ record.raw_xml }}</pre>
      </section>
    </div>
  </aside>
</template>
