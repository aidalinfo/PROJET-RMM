<script lang="ts">
/**
 * Caractères qui changent ce qu'on lit sans se voir : contrôles C0/C1 (sauf tabulation), retour chariot
 * isolé, espaces de largeur nulle, séparateurs de ligne Unicode, contrôles de sens d'écriture (attaque
 * « Trojan Source »), indicateur d'ordre des octets.
 */
const HIDDEN = /[\u0000-\u0008\u000B-\u001F\u007F-\u009F\u200B-\u200F\u2028-\u202E\u2060-\u2064\u2066-\u2069\uFEFF]/g

export interface ScriptLine {
  text: string
  hidden: boolean
}

/** Lignes affichées : caractères cachés rendus visibles (`⟦U+202E⟧`), sans rien retirer d'autre. */
export function scriptLines(script: string): ScriptLine[] {
  const lines = script.split(/\r?\n/)
  // Un saut de ligne final ne fait pas une ligne de plus.
  if (lines.length > 1 && lines[lines.length - 1] === '') lines.pop()
  return lines.map((line) => {
    let hidden = false
    const text = line.replace(HIDDEN, (c) => {
      hidden = true
      return `⟦U+${(c.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, '0')}⟧`
    })
    return { text, hidden }
  })
}
</script>

<script setup lang="ts">
// Texte INTÉGRAL d'un script, en chasse fixe, numéroté ligne à ligne, avec son empreinte SHA-256 (écran
// de validation des actions des agents IA, spec 2026-11-30-mcp-v2-actions §4.6 ; détail d'une exécution).
// Rien n'est tronqué ni replié : les longues lignes passent à la ligne au lieu de cacher leur fin hors du
// cadre, et les caractères invisibles sont rendus visibles et signalés. L'empreinte annoncée par le
// serveur est recalculée dans le navigateur sur le texte reçu (UTF-8) : un écart est signalé.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'
import { sha256Hex } from '~/utils/sha256'

const props = defineProps<{ script: string; sha256?: string | null }>()
const { t } = useI18n()

const lines = computed(() => scriptLines(props.script))
const hasHidden = computed(() => lines.value.some((l) => l.hidden))
const computedSha = computed(() => sha256Hex(new TextEncoder().encode(props.script)))
const announced = computed(() => props.sha256?.trim().toLowerCase() || null)
const shaMatches = computed(() => announced.value === null || announced.value === computedSha.value)
</script>

<template>
  <div class="flex flex-col gap-2" data-test="script-viewer">
    <div class="rounded-(--radius-sm) bg-(--term-bg) text-[oklch(0.9_0.01_260)] overflow-y-auto max-h-[70vh]">
      <table class="w-full border-collapse font-mono text-[12.5px] leading-[1.6]" :aria-label="t('scriptViewer.label')">
        <tbody>
          <tr v-for="(line, i) in lines" :key="i" :class="line.hidden ? 'bg-[oklch(0.45_0.12_25/.35)]' : ''" data-test="script-line">
            <td class="w-[1%] whitespace-nowrap align-top select-none text-right pl-3 pr-3 text-[oklch(0.62_0.01_260)] border-r border-[oklch(1_0_0/.08)]" data-test="script-line-number">{{ i + 1 }}</td>
            <td class="align-top pl-3 pr-4 whitespace-pre-wrap break-all" data-test="script-line-text">{{ line.text }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="hasHidden" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-[13px]" data-test="script-hidden-chars">
      <RmmIcon name="warning" :size="18" class="text-(--err)" />
      <span>{{ t('scriptViewer.hiddenChars') }}</span>
    </div>
    <div class="flex items-center gap-2 flex-wrap text-xs text-(--text-2)">
      <span>{{ t('scriptViewer.lines', { count: lines.length }) }}</span>
      <template v-if="announced">
        <span>·</span>
        <span>{{ t('scriptViewer.sha256') }}</span>
        <code class="font-mono text-[11.5px] break-all text-(--text)" data-test="script-sha256">{{ announced }}</code>
        <span v-if="shaMatches" class="inline-flex items-center gap-1 text-(--ok)" data-test="script-sha256-ok"><RmmIcon name="check-circle" :size="14" />{{ t('scriptViewer.verified') }}</span>
      </template>
    </div>
    <div v-if="!shaMatches" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-[13px]" data-test="script-sha256-mismatch">
      <RmmIcon name="error" :size="18" class="text-(--err)" />
      <span>{{ t('scriptViewer.mismatch') }}</span>
    </div>
  </div>
</template>
