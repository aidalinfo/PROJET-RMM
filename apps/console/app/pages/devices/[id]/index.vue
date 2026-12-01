<script setup lang="ts">
// Onglet « Général » du détail (maquette §3.6, lot 1) : dernier inventaire complet (système, matériel,
// disques, réseau, utilisateurs connectés) et carte « Agent ». Les jauges processeur et mémoire de la
// maquette supposent une supervision en temps réel (N1) : seules les jauges des disques sont montrées.
// Téléphone Android (lot 13, ADR 0020) : tuiles de l'appareil (modèle, version d'Android, correctif de
// sécurité, batterie, réseau, nom donné par l'utilisateur), lues dans `inventory.mobile` ; le stockage
// reste dans les jauges des disques.
import type { Schemas } from '@rmm/api-client'

import { useDeviceContext } from '~/composables/useDeviceContext'
import { useMachineGroups } from '~/composables/useMachineGroups'
import { apiErrorKey } from '~/utils/api-errors'
import { formatBytes, formatDateTime, formatPercent, formatRelative } from '~/utils/parc-format'

type Inventory = Schemas['InventoryDto']

const { t, locale } = useI18n()
const api = useRmmClient()
const { machine } = useDeviceContext()
const { groupName } = useMachineGroups()

const inventory = ref<Inventory | null>(null)
const state = ref<'pending' | 'success' | 'missing' | 'error'>('pending')
const errorText = ref<string | null>(null)

async function load() {
  const m = machine.value
  if (!m) return
  state.value = 'pending'
  try {
    const { data, error, response } = await api.GET('/machines/{id}/inventory', { params: { path: { id: m.id } } })
    if (error || !data) {
      state.value = response?.status === 404 ? 'missing' : 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    inventory.value = data
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
watch(() => machine.value?.id, () => void load(), { immediate: true })

interface Row {
  k: string
  v: string
  mono?: boolean
}

const systemRows = computed<Row[]>(() => {
  const inv = inventory.value
  if (!inv) return []
  const hw = inv.hardware
  const rows: Row[] = [
    { k: t('devices.general.os'), v: `${inv.os.name} ${inv.os.version}`.trim() },
    { k: t('devices.general.build'), v: inv.os.build, mono: true },
    { k: t('devices.general.arch'), v: inv.os.arch, mono: true },
  ]
  if (inv.domain) rows.push({ k: t('devices.general.domain'), v: inv.domain })
  if (hw) {
    const model = [hw.manufacturer, hw.model].filter(Boolean).join(' ')
    if (model) rows.push({ k: t('devices.general.model'), v: model })
    rows.push({ k: t('devices.general.cpu'), v: hw.cpu_model })
    rows.push({ k: t('devices.general.cores'), v: t('devices.general.coresValue', { cores: hw.cpu_cores, threads: hw.cpu_threads }) })
    rows.push({ k: t('devices.general.memory'), v: formatBytes(hw.memory_bytes, locale.value) })
    if (hw.serial_number) rows.push({ k: t('devices.general.serial'), v: hw.serial_number, mono: true })
  }
  if (inv.boot_time) rows.push({ k: t('devices.general.bootTime'), v: formatDateTime(inv.boot_time, locale.value) })
  return rows
})

const disks = computed(() =>
  (inventory.value?.disks ?? []).map((d) => {
    const used = Math.max(0, d.total_bytes - d.free_bytes)
    const ratio = d.total_bytes > 0 ? used / d.total_bytes : 0
    return {
      name: d.mount_point,
      fs: d.file_system ?? '',
      value: t('devices.general.diskValue', { free: formatBytes(d.free_bytes, locale.value), total: formatBytes(d.total_bytes, locale.value) }),
      pct: formatPercent(ratio, locale.value),
      width: `${Math.round(ratio * 100)}%`,
      tone: ratio >= 0.9 ? 'bg-(--err)' : ratio >= 0.75 ? 'bg-(--warn)' : 'bg-(--accent)',
    }
  }),
)

interface Tile {
  key: string
  icon: string
  label: string
  value: string
  sub?: string
  /** Jauge (0 à 1), pour la batterie. */
  ratio?: number
}

const android = computed(() => machine.value?.os_family === 'android')
const NETWORKS = new Set(['wifi', 'cellular', 'ethernet', 'none'])

const mobileTiles = computed<Tile[]>(() => {
  const inv = inventory.value
  if (!inv || !android.value) return []
  const m = inv.mobile
  const unknown = t('devices.mobile.unknown')
  const model = [inv.hardware?.manufacturer, inv.hardware?.model].filter(Boolean).join(' ')
  const battery = m?.battery_percent
  const network = m?.network?.trim()
  const tiles: Tile[] = [
    { key: 'model', icon: 'mobile-2', label: t('devices.mobile.model'), value: model || unknown, sub: m?.device_name ? t('devices.mobile.deviceName', { name: m.device_name }) : undefined },
    { key: 'android', icon: 'android', label: t('devices.mobile.android'), value: inv.os.version ? t('devices.mobile.androidValue', { version: inv.os.version }) : unknown, sub: inv.os.build || undefined },
    { key: 'patch', icon: 'security', label: t('devices.mobile.securityPatch'), value: m?.security_patch || unknown },
    {
      key: 'battery',
      icon: m?.charging ? 'battery-charging-full' : 'battery-full',
      label: t('devices.mobile.battery'),
      value: battery === undefined || battery === null ? unknown : formatPercent(battery / 100, locale.value),
      sub: m?.charging === undefined || m?.charging === null ? undefined : m.charging ? t('devices.mobile.charging') : t('devices.mobile.notCharging'),
      ratio: battery === undefined || battery === null ? undefined : Math.min(1, Math.max(0, battery / 100)),
    },
    { key: 'network', icon: 'wifi', label: t('devices.mobile.network'), value: network ? (NETWORKS.has(network) ? t(`devices.mobile.networks.${network}`) : network) : unknown },
  ]
  return tiles
})

const agentRows = computed<Row[]>(() => {
  const m = machine.value
  if (!m) return []
  const rows: Row[] = [
    { k: t('devices.general.agentVersion'), v: m.agent_version, mono: true },
    { k: t('devices.general.status'), v: m.disabled_at ? t('devices.status.disabled') : t(`devices.status.${m.status}`) },
    { k: t('devices.general.lastSeen'), v: m.status === 'online' && !m.disabled_at ? t('devices.now') : m.last_seen_at ? formatRelative(m.last_seen_at, locale.value) : t('devices.never') },
    { k: t('devices.general.group'), v: groupName(m.group_id) },
    { k: t('devices.general.enrolled'), v: formatDateTime(m.enrolled_at, locale.value) },
  ]
  if (inventory.value) rows.push({ k: t('devices.general.inventoryAt'), v: formatDateTime(inventory.value.collected_at, locale.value) })
  if (m.disabled_at) rows.push({ k: t('devices.general.disabledAt'), v: formatDateTime(m.disabled_at, locale.value) })
  return rows
})
</script>

<template>
  <div class="flex gap-5 flex-wrap items-start">
    <div class="flex-[1.6_1_480px] min-w-0 flex flex-col gap-5">
      <div v-if="state === 'pending'" class="rmm-card p-6 flex flex-col gap-3" data-test="inventory-pending">
        <div class="h-4 w-32 rounded bg-(--surface-2)" /><div class="h-3 w-full rounded bg-(--surface-2)" /><div class="h-3 w-2/3 rounded bg-(--surface-2)" />
      </div>
      <div v-else-if="state === 'missing'" class="rmm-card px-6 py-12 text-center text-(--text-2)" data-test="inventory-missing">{{ $t('devices.general.noInventory') }}</div>
      <div v-else-if="state === 'error'" class="rmm-card px-6 py-12 text-center text-(--text-2)" data-test="inventory-error">
        {{ $t('devices.general.inventoryError') }} <span class="text-(--text-3)">{{ errorText }}</span>
        <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
      </div>
      <template v-else-if="inventory">
        <section v-if="android" class="rmm-card p-6 flex flex-col gap-5" data-test="mobile">
          <h2 class="rmm-h2">{{ $t('devices.mobile.title') }}</h2>
          <div class="grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] gap-3">
            <div v-for="tile in mobileTiles" :key="tile.key" class="flex flex-col gap-2 p-4 rounded-(--radius-sm) bg-(--surface-2)" :data-test="`mobile-${tile.key}`">
              <div class="flex items-center gap-1.5 text-[13px] text-(--text-2)"><RmmIcon :name="tile.icon" :size="16" /><span class="truncate">{{ tile.label }}</span></div>
              <div class="text-[15px] font-semibold break-words">{{ tile.value }}</div>
              <div v-if="tile.ratio !== undefined" class="h-1.5 rounded-[3px] bg-(--border) overflow-hidden"><div class="h-full rounded-[3px]" :class="tile.ratio <= 0.15 ? 'bg-(--err)' : tile.ratio <= 0.3 ? 'bg-(--warn)' : 'bg-(--ok)'" :style="{ width: `${Math.round(tile.ratio * 100)}%` }" /></div>
              <div v-if="tile.sub" class="text-xs text-(--text-3) break-words">{{ tile.sub }}</div>
            </div>
          </div>
        </section>
        <section class="rmm-card p-6 flex flex-col gap-5">
          <h2 class="rmm-h2">{{ $t('devices.general.system') }}</h2>
          <div v-if="disks.length" class="grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] gap-3" data-test="disks">
            <div v-for="d in disks" :key="d.name" class="flex flex-col gap-2 p-4 rounded-(--radius-sm) bg-(--surface-2)">
              <div class="flex justify-between text-[13px] text-(--text-2)"><span class="truncate">{{ $t('devices.general.disk', { name: d.name }) }}</span><span class="font-mono">{{ d.pct }}</span></div>
              <div class="text-[15px] font-semibold">{{ d.value }}</div>
              <div class="h-1.5 rounded-[3px] bg-(--border) overflow-hidden"><div class="h-full rounded-[3px]" :class="d.tone" :style="{ width: d.width }" /></div>
            </div>
          </div>
          <div>
            <div v-for="r in systemRows" :key="r.k" class="grid grid-cols-[170px_minmax(0,1fr)] gap-4 py-[11px] border-t border-(--border)">
              <span class="text-(--text-2)">{{ r.k }}</span><span :class="r.mono ? 'font-mono text-[13px]' : ''">{{ r.v }}</span>
            </div>
          </div>
        </section>
        <section class="rmm-card p-6 flex flex-col gap-3" data-test="network">
          <h2 class="rmm-h2">{{ $t('devices.general.network') }}</h2>
          <div v-if="inventory.network.length === 0" class="text-(--text-2)">{{ $t('devices.general.noNetwork') }}</div>
          <div v-for="n in inventory.network" :key="n.name" class="grid grid-cols-[170px_minmax(0,1fr)] gap-4 py-[11px] border-t border-(--border)">
            <span class="text-(--text-2) truncate" :title="n.name">{{ n.name }}</span>
            <div class="flex flex-col gap-0.5 font-mono text-[13px] min-w-0">
              <span v-for="a in n.addresses" :key="a" class="break-all">{{ a }}</span>
              <span v-if="n.mac_address" class="text-(--text-3)">{{ $t('devices.general.mac', { mac: n.mac_address }) }}</span>
            </div>
          </div>
        </section>
      </template>
    </div>
    <div class="flex-[1_1_300px] min-w-0 flex flex-col gap-5">
      <section class="rmm-card p-6 flex flex-col gap-3">
        <h2 class="rmm-h2">{{ $t('devices.general.agent') }}</h2>
        <div>
          <div v-for="r in agentRows" :key="r.k" class="flex justify-between gap-4 py-2.5 border-t border-(--border)">
            <span class="text-(--text-2)">{{ r.k }}</span><span class="text-right" :class="r.mono ? 'font-mono text-[13px]' : ''">{{ r.v }}</span>
          </div>
          <div class="flex flex-col gap-1 py-2.5 border-t border-(--border)">
            <span class="text-(--text-2)">{{ $t('devices.general.agentId') }}</span>
            <span class="font-mono text-xs break-all text-(--text-2)">{{ machine?.agent_id }}</span>
          </div>
        </div>
      </section>
      <section v-if="inventory" class="rmm-card p-6 flex flex-col gap-3" data-test="logged-on">
        <h2 class="rmm-h2">{{ $t('devices.general.loggedOn') }}</h2>
        <div v-if="inventory.logged_on_users.length === 0" class="text-(--text-2)">{{ $t('devices.general.noUser') }}</div>
        <div v-for="u in inventory.logged_on_users" :key="u" class="flex items-center gap-2.5 py-2 border-t border-(--border)">
          <RmmIcon name="person" :size="18" class="text-(--text-2)" /><span class="truncate">{{ u }}</span>
        </div>
      </section>
    </div>
  </div>
</template>
