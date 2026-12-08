<script setup lang="ts">
// Blocs d'une page de l'aide (ADR 0016) : titres avec ancre, paragraphes, listes, blocs de code avec
// copie, encadrés. Rendu par composants à partir de l'arbre du lecteur de @rmm/user-docs, jamais par
// `v-html`. Blocs de code : barre avec le langage et « Copier » (maquette de l'aide).
import type { Block, CalloutKind } from '@rmm/user-docs'
import { ref } from 'vue'

import RmmIcon from '~/components/RmmIcon.vue'
import UserDocInline from '~/components/UserDocInline.vue'

defineProps<{ blocks: readonly Block[] }>()

const calloutTone: Record<CalloutKind, { box: string; icon: string; iconClass: string }> = {
  note: { box: 'bg-(--accent-soft)', icon: 'info', iconClass: 'text-(--accent-strong)' },
  tip: { box: 'bg-(--ok-soft)', icon: 'check-circle', iconClass: 'text-(--ok)' },
  warning: { box: 'bg-(--warn-soft)', icon: 'warning', iconClass: 'text-(--warn)' },
}

const copied = ref<number | null>(null)
let timer: ReturnType<typeof setTimeout> | undefined
async function copy(i: number, text: string) {
  try {
    await navigator.clipboard.writeText(text)
    copied.value = i
    clearTimeout(timer)
    timer = setTimeout(() => (copied.value = null), 1600)
  } catch {
    copied.value = null
  }
}
</script>

<template>
  <template v-for="(block, i) in blocks" :key="i">
    <h2 v-if="block.type === 'heading' && block.level === 2" :id="block.id" class="m-0 mt-4 text-section font-semibold tracking-[-0.025em] scroll-mt-20"><UserDocInline :nodes="block.children" /></h2>
    <h3 v-else-if="block.type === 'heading'" :id="block.id" class="m-0 mt-2 text-read font-semibold scroll-mt-20"><UserDocInline :nodes="block.children" /></h3>
    <p v-else-if="block.type === 'paragraph'" class="m-0 leading-relaxed"><UserDocInline :nodes="block.children" /></p>
    <component :is="block.ordered ? 'ol' : 'ul'" v-else-if="block.type === 'list'" class="m-0 pl-6 flex flex-col gap-1.5 leading-relaxed" :class="block.ordered ? 'list-decimal' : 'list-disc'">
      <li v-for="(item, j) in block.items" :key="j"><UserDocInline :nodes="item" /></li>
    </component>
    <div v-else-if="block.type === 'code'" class="rounded-(--radius-sm) bg-(--term-bg) overflow-hidden" data-test="doc-code">
      <div class="flex items-center gap-2 h-9 pl-3.5 pr-1.5 border-b border-[oklch(1_0_0/.08)]">
        <RmmIcon name="terminal" :size="16" class="text-[oklch(0.72_0.01_260)]" />
        <span class="flex-1 text-small text-[oklch(0.8_0.01_260)]">{{ $t(block.lang === 'powershell' ? 'help.code.powershell' : 'help.code.shell') }}</span>
        <button type="button" class="flex items-center gap-1.5 h-[26px] px-2.5 rounded-md border-none bg-[oklch(1_0_0/.08)] text-small cursor-pointer" :class="copied === i ? 'text-[oklch(0.8_0.15_150)]' : 'text-[oklch(0.85_0.01_260)]'" data-test="doc-copy" @click="copy(i, block.text)">
          <RmmIcon :name="copied === i ? 'check' : 'content-copy'" :size="15" />{{ $t(copied === i ? 'parc.copied' : 'parc.copy') }}
        </button>
      </div>
      <pre class="m-0 px-4 py-3.5 font-mono text-ui leading-relaxed text-[oklch(0.92_0.01_260)] whitespace-pre-wrap break-all">{{ block.text }}</pre>
    </div>
    <div v-else-if="block.type === 'callout'" role="note" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) text-body" :class="calloutTone[block.kind].box" :data-test="`doc-callout-${block.kind}`">
      <RmmIcon :name="calloutTone[block.kind].icon" :size="18" :class="calloutTone[block.kind].iconClass" />
      <div class="flex-1 min-w-0 flex flex-col gap-2"><UserDocBlocks :blocks="block.blocks" /></div>
    </div>
  </template>
</template>
