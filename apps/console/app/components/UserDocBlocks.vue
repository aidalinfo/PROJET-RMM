<script setup lang="ts">
// Blocs d'une page de l'aide (ADR 0016) : titres avec ancre, paragraphes, listes, blocs de code avec
// copie, encadrés. Rendu par composants à partir de l'arbre du lecteur de @rmm/user-docs, jamais par
// `v-html`.
import type { Block, CalloutKind } from '@rmm/user-docs'
import { ref } from 'vue'

import RmmIcon from '~/components/RmmIcon.vue'
import UserDocInline from '~/components/UserDocInline.vue'

defineProps<{ blocks: readonly Block[] }>()

const calloutTone: Record<CalloutKind, { box: string; icon: string; iconClass: string }> = {
  note: { box: 'bg-(--accent-soft)', icon: 'info', iconClass: 'text-(--accent)' },
  tip: { box: 'bg-(--ok-soft)', icon: 'check-circle', iconClass: 'text-(--ok)' },
  warning: { box: 'bg-(--warn-soft)', icon: 'warning', iconClass: 'text-(--warn)' },
}

const copied = ref<number | null>(null)
async function copy(i: number, text: string) {
  try {
    await navigator.clipboard.writeText(text)
    copied.value = i
  } catch {
    copied.value = null
  }
}
</script>

<template>
  <template v-for="(block, i) in blocks" :key="i">
    <h2 v-if="block.type === 'heading' && block.level === 2" :id="block.id" class="rmm-h2 mt-4 scroll-mt-20"><UserDocInline :nodes="block.children" /></h2>
    <h3 v-else-if="block.type === 'heading'" :id="block.id" class="m-0 mt-2 text-base font-semibold scroll-mt-20"><UserDocInline :nodes="block.children" /></h3>
    <p v-else-if="block.type === 'paragraph'" class="m-0 leading-relaxed"><UserDocInline :nodes="block.children" /></p>
    <component :is="block.ordered ? 'ol' : 'ul'" v-else-if="block.type === 'list'" class="m-0 pl-6 flex flex-col gap-1.5 leading-relaxed" :class="block.ordered ? 'list-decimal' : 'list-disc'">
      <li v-for="(item, j) in block.items" :key="j"><UserDocInline :nodes="item" /></li>
    </component>
    <div v-else-if="block.type === 'code'" class="relative rounded-(--radius-sm) bg-(--term-bg) text-[oklch(0.92_0.01_260)]" data-test="doc-code">
      <pre class="m-0 px-3.5 py-3 pr-12 font-mono text-[12.5px] whitespace-pre-wrap break-all">{{ block.text }}</pre>
      <button type="button" class="absolute top-2 right-2 size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-inherit cursor-pointer hover:bg-[oklch(1_0_0/.08)]" :title="$t('parc.copy')" data-test="doc-copy" @click="copy(i, block.text)">
        <RmmIcon :name="copied === i ? 'check' : 'content-copy'" :size="18" />
      </button>
    </div>
    <div v-else-if="block.type === 'callout'" role="note" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) text-[13.5px]" :class="calloutTone[block.kind].box" :data-test="`doc-callout-${block.kind}`">
      <RmmIcon :name="calloutTone[block.kind].icon" :size="18" :class="calloutTone[block.kind].iconClass" />
      <div class="flex-1 min-w-0 flex flex-col gap-2"><UserDocBlocks :blocks="block.blocks" /></div>
    </div>
  </template>
</template>
