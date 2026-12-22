<script setup lang="ts">
// Champs d'une version de paquet (ADR 0005) : MSI ou EXE silencieux déposés sur le serveur, ou winget
// par identifiant exact, pour Windows ; `.deb` ou `.rpm` déposés sur le serveur, pour Linux (lot 9). Les
// problèmes de saisie sont signalés sous le champ concerné. `part` n'affiche que le choix du type
// (étape d'un assistant) ou que les champs (correction d'une version, dont le type ne change pas).
import { PACKAGE_KINDS, versionProblems, type VersionDraft } from '~/utils/packages'

const draft = defineModel<VersionDraft>({ required: true })
withDefaults(defineProps<{ showProblems?: boolean; part?: 'all' | 'kind' | 'fields'; fileName?: string | null }>(), { part: 'all' })

const problems = computed(() => versionProblems(draft.value))
const kindIcon = { msi: 'deployed-code', exe: 'terminal', winget: 'download', deb: 'inventory-2', rpm: 'inventory-2' } as const
/** Arguments : propriétés MSI, arguments silencieux EXE, options d'apt-get ou de dnf. */
const argsKey = computed(() => (draft.value.kind === 'exe' ? 'Exe' : draft.value.kind === 'deb' || draft.value.kind === 'rpm' ? 'Linux' : 'Msi'))

function set<K extends keyof VersionDraft>(key: K, value: VersionDraft[K]) {
  draft.value = { ...draft.value, [key]: value }
}
</script>

<template>
  <div class="flex flex-col gap-[18px]">
    <div v-if="part !== 'fields'" class="flex flex-col gap-2">
      <span class="rmm-label">{{ $t('packages.version.kind') }}</span>
      <div class="grid grid-cols-1 sm:grid-cols-3 gap-2" role="radiogroup">
        <button
          v-for="k in PACKAGE_KINDS"
          :key="k"
          type="button"
          role="radio"
          :aria-checked="draft.kind === k"
          class="flex items-start gap-2.5 p-3 rounded-(--radius-sm) border text-left cursor-pointer"
          :class="draft.kind === k ? 'border-(--accent) bg-(--accent-soft)' : 'border-(--border) bg-(--surface) hover:bg-(--surface-2)'"
          :data-kind="k"
          @click="set('kind', k)"
        >
          <RmmIcon :name="kindIcon[k]" :size="20" :class="draft.kind === k ? 'text-(--accent-strong)' : 'text-(--text-2)'" />
          <span class="flex flex-col gap-0.5">
            <span class="font-semibold text-ui">{{ $t(`packages.kinds.${k}`) }}</span>
            <span class="text-small text-(--text-2)">{{ $t(`packages.kindHelp.${k}`) }}</span>
          </span>
        </button>
      </div>
    </div>

    <template v-if="part !== 'kind'">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('packages.version.version') }}</span>
        <input :value="draft.version" class="rmm-input font-mono" autocomplete="off" :placeholder="$t('packages.version.versionPlaceholder')" data-test="version" @input="set('version', ($event.target as HTMLInputElement).value)">
        <span v-if="showProblems && problems.includes('version')" class="text-small text-(--err)">{{ $t('packages.version.problems.version') }}</span>
      </label>

      <template v-if="draft.kind === 'winget'">
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('packages.version.wingetId') }}</span>
          <input :value="draft.wingetId" class="rmm-input font-mono" autocomplete="off" spellcheck="false" :placeholder="$t('packages.version.wingetIdPlaceholder')" data-test="winget-id" @input="set('wingetId', ($event.target as HTMLInputElement).value)">
          <span class="text-small text-(--text-2)">{{ $t('packages.version.wingetIdHelp') }}</span>
          <span v-if="showProblems && problems.includes('wingetId')" class="text-small text-(--err)">{{ $t('packages.version.problems.wingetId') }}</span>
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('packages.version.wingetVersion') }}</span>
          <input :value="draft.wingetVersion" class="rmm-input font-mono" autocomplete="off" :placeholder="$t('packages.version.wingetVersionPlaceholder')" data-test="winget-version" @input="set('wingetVersion', ($event.target as HTMLInputElement).value)">
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('packages.version.wingetSource') }}</span>
          <input :value="draft.wingetSource" class="rmm-input font-mono" autocomplete="off" spellcheck="false" :placeholder="$t('packages.version.wingetSourcePlaceholder')" data-test="winget-source" @input="set('wingetSource', ($event.target as HTMLInputElement).value)">
          <span class="text-small text-(--text-2)">{{ $t('packages.version.wingetSourceHelp') }}</span>
          <span v-if="showProblems && problems.includes('wingetSource')" class="text-small text-(--err)">{{ $t('packages.version.problems.wingetSource') }}</span>
        </label>
    </template>
    <label v-else class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t(`packages.version.args${argsKey}`) }}</span>
      <textarea :value="draft.args" rows="3" class="rmm-input h-auto! py-2 font-mono text-ui" spellcheck="false" :placeholder="$t(`packages.version.args${argsKey}Placeholder`)" data-test="args" @input="set('args', ($event.target as HTMLTextAreaElement).value)" />
      <span class="text-small text-(--text-2)" data-test="args-help">{{ $t(`packages.version.args${argsKey}Help`) }}</span>
      <span v-if="showProblems && problems.includes('args')" class="text-small text-(--err)">{{ $t('packages.version.problems.args') }}</span>
      <PackageArgsWarning :kind="draft.kind" :args="draft.args" :file-name="fileName" />
    </label>

    <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('packages.version.exitCodes') }}</span>
        <input :value="draft.exitCodes" class="rmm-input font-mono" autocomplete="off" :placeholder="$t('packages.version.exitCodesPlaceholder')" data-test="exit-codes" @input="set('exitCodes', ($event.target as HTMLInputElement).value)">
        <span class="text-small text-(--text-2)">{{ $t('packages.version.exitCodesHelp') }}</span>
        <span v-if="showProblems && problems.includes('exitCodes')" class="text-small text-(--err)">{{ $t('packages.version.problems.exitCodes') }}</span>
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('packages.version.timeout') }}</span>
        <input :value="draft.timeoutSecs" type="number" min="1" max="86400" class="rmm-input font-mono" data-test="timeout" @input="set('timeoutSecs', Number(($event.target as HTMLInputElement).value))">
        <span v-if="showProblems && problems.includes('timeout')" class="text-small text-(--err)">{{ $t('packages.version.problems.timeout') }}</span>
      </label>
    </div>
    </template>
  </div>
</template>
