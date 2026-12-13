<script setup lang="ts">
// Création ou modification d'une fenêtre de maintenance : jours, heure d'ouverture, durée (la fenêtre
// peut passer minuit) et **fuseau horaire explicite** — « 22 h » n'a de sens que dans un fuseau (lot 5
// critère 3). Le fuseau du navigateur est proposé, jamais imposé en silence : il est affiché et choisi.
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { browserTimeZone, inRange, isHourMinute, LIMITS, timeZones, WEEKDAYS, windowEnd, type Weekday } from '~/utils/packages'

const open = defineModel<boolean>('open', { default: false })
const props = defineProps<{ current?: Schemas['MaintenanceWindowDto'] | null }>()
const emit = defineEmits<{ saved: [window: Schemas['MaintenanceWindowDto']] }>()

const { t } = useI18n()
const api = useRmmClient()

const zones = timeZones()
const name = ref('')
const days = ref<Weekday[]>([])
const startTime = ref('22:00')
const duration = ref(120)
const timezone = ref(browserTimeZone())
const showProblems = ref(false)
const pending = ref(false)
const errorText = ref<string | null>(null)

watch(open, (value) => {
  if (!value) return
  const w = props.current
  name.value = w?.name ?? ''
  days.value = w ? [...w.days] : ['monday', 'tuesday', 'wednesday', 'thursday', 'friday']
  startTime.value = w?.start_time ?? '22:00'
  duration.value = w?.duration_minutes ?? 120
  timezone.value = w?.timezone ?? browserTimeZone()
  showProblems.value = false
  errorText.value = null
}, { immediate: true })

const zoneOptions = computed(() => (zones.includes(timezone.value) ? zones : [timezone.value, ...zones]))
const end = computed(() => windowEnd(startTime.value, duration.value))
const problems = computed(() => ({
  name: !name.value.trim(),
  days: days.value.length === 0,
  start: !isHourMinute(startTime.value),
  duration: !inRange(duration.value, LIMITS.duration.min, LIMITS.duration.max),
  timezone: !timezone.value,
}))
const valid = computed(() => !Object.values(problems.value).some(Boolean))

function toggleDay(day: Weekday) {
  days.value = days.value.includes(day) ? days.value.filter((d) => d !== day) : WEEKDAYS.filter((d) => d === day || days.value.includes(d))
}

async function save() {
  showProblems.value = true
  if (!valid.value || pending.value) return
  pending.value = true
  errorText.value = null
  const body = { name: name.value.trim(), days: days.value, start_time: startTime.value, duration_minutes: duration.value, timezone: timezone.value }
  try {
    const res = props.current
      ? await api.PATCH('/maintenance-windows/{id}', { params: { path: { id: props.current.id } }, body })
      : await api.POST('/maintenance-windows', { body })
    if (res.error || !res.data) {
      errorText.value = t(apiErrorKey(res.error))
      return
    }
    emit('saved', res.data)
    open.value = false
  } catch (e) {
    errorText.value = t(apiErrorKey(e))
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <RmmModal
    v-model:open="open"
    icon="schedule"
    width="560px"
    :title="current ? $t('maintenance.editTitle') : $t('maintenance.newTitle')"
    :description="$t('maintenance.formDescription')"
    :primary-label="current ? $t('common.save') : $t('maintenance.create')"
    :primary-disabled="pending"
    @primary="save"
  >
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('maintenance.fields.name') }}</span>
      <input v-model="name" class="rmm-input" autocomplete="off" :placeholder="$t('maintenance.fields.namePlaceholder')" data-test="window-name">
      <span v-if="showProblems && problems.name" class="text-small text-(--err)">{{ $t('maintenance.problems.name') }}</span>
    </label>
    <div class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('maintenance.fields.days') }}</span>
      <div class="flex gap-1.5 flex-wrap" role="group" :aria-label="$t('maintenance.fields.days')">
        <button
          v-for="d in WEEKDAYS"
          :key="d"
          type="button"
          :aria-pressed="days.includes(d)"
          class="h-11 min-[960px]:h-9 min-w-12 px-2.5 rounded-(--radius-sm) border text-ui font-medium cursor-pointer"
          :class="days.includes(d) ? 'border-(--accent) bg-(--accent) text-(--accent-ink)' : 'border-(--border) bg-(--surface) text-(--text-2) hover:bg-(--surface-2)'"
          :title="$t(`maintenance.days.${d}`)"
          :data-day="d"
          @click="toggleDay(d)"
        >
          {{ $t(`maintenance.daysShort.${d}`) }}
        </button>
      </div>
      <span v-if="showProblems && problems.days" class="text-small text-(--err)">{{ $t('maintenance.problems.days') }}</span>
    </div>
    <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('maintenance.fields.start') }}</span>
        <input v-model="startTime" type="time" step="60" class="rmm-input font-mono" data-test="window-start">
        <span v-if="showProblems && problems.start" class="text-small text-(--err)">{{ $t('maintenance.problems.start') }}</span>
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('maintenance.fields.duration') }}</span>
        <input v-model.number="duration" type="number" min="1" max="1440" class="rmm-input font-mono" data-test="window-duration">
        <span v-if="showProblems && problems.duration" class="text-small text-(--err)">{{ $t('maintenance.problems.duration') }}</span>
      </label>
    </div>
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('maintenance.fields.timezone') }}</span>
      <select v-model="timezone" class="rmm-input cursor-pointer font-mono" data-test="window-timezone">
        <option v-for="z in zoneOptions" :key="z" :value="z">{{ z }}</option>
      </select>
      <span class="text-small text-(--text-2)">{{ $t('maintenance.fields.timezoneHelp') }}</span>
    </label>
    <div v-if="valid" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--accent-soft) text-ui" role="note" data-test="window-summary">
      <RmmIcon name="schedule" :size="18" class="text-(--accent-strong)" />
      <span>{{ $t(end.nextDay ? 'maintenance.summaryNextDay' : 'maintenance.summary', { start: startTime, end: end.time, zone: timezone }) }}</span>
    </div>
    <FormError :message="errorText" />
  </RmmModal>
</template>
