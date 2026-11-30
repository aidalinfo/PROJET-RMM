<script setup lang="ts">
// Corps d'une page de l'aide (maquette « Aide ») : sections de niveau 2 en étapes numérotées reliées
// par un trait (`steps`), ou repliables (`faq`, dépannage). Chaque section garde son vrai `<h2 id>` :
// les liens `./page.md#ancre` y mènent. Le contenu de chaque section est rendu par UserDocBlocks.
import { ref, watch } from 'vue'

import RmmIcon from '~/components/RmmIcon.vue'
import UserDocBlocks from '~/components/UserDocBlocks.vue'
import UserDocInline from '~/components/UserDocInline.vue'
import type { UserDocSection } from '~/utils/user-docs'

const props = defineProps<{
  sections: readonly UserDocSection[]
  layout: 'steps' | 'faq'
  /** Section à déplier (ancre de l'adresse), en mise en page `faq`. */
  openId?: string | null
}>()

const open = ref(new Set<string>())

function toggle(id: string) {
  const next = new Set(open.value)
  if (!next.delete(id)) next.add(id)
  open.value = next
}

watch(
  () => props.openId,
  (id) => {
    if (id && !open.value.has(id)) open.value = new Set(open.value).add(id)
  },
  { immediate: true },
)
</script>

<template>
  <div v-if="layout === 'steps'" class="flex flex-col">
    <section v-for="(section, i) in sections" :key="section.id" class="grid grid-cols-[32px_minmax(0,1fr)] gap-[18px]" data-test="doc-step">
      <div class="flex flex-col items-center">
        <span class="size-[30px] flex-none grid place-items-center rounded-full border border-(--border) bg-(--surface) font-mono text-[13px] font-medium" data-test="doc-step-marker">
          <template v-if="section.step !== null">{{ section.step }}</template>
          <span v-else class="size-1.5 rounded-full bg-(--text-3)" />
        </span>
        <span class="flex-1 w-px my-1.5" :class="i < sections.length - 1 ? 'bg-(--border)' : 'bg-transparent'" />
      </div>
      <div class="min-w-0 flex flex-col gap-3 pt-[3px] pb-9">
        <h2 :id="section.id" class="m-0 text-[17px] font-semibold tracking-[-0.015em] scroll-mt-20" data-help-section><UserDocInline :nodes="section.title" /></h2>
        <UserDocBlocks :blocks="section.blocks" />
      </div>
    </section>
  </div>
  <div v-else class="rmm-card overflow-hidden flex flex-col">
    <section v-for="(section, i) in sections" :key="section.id" :class="{ 'border-t border-(--border)': i > 0 }" data-test="doc-faq">
      <h2 :id="section.id" class="m-0 scroll-mt-20" data-help-section>
        <button
          type="button"
          class="w-full flex items-center gap-3 px-5 py-4 border-none bg-transparent text-left text-(--text) text-[15px] font-semibold cursor-pointer hover:bg-(--surface-2)"
          :aria-expanded="open.has(section.id)"
          :aria-controls="`${section.id}-body`"
          data-test="doc-faq-toggle"
          @click="toggle(section.id)"
        >
          <RmmIcon name="error" :size="20" class="text-(--warn)" />
          <span class="flex-1"><UserDocInline :nodes="section.title" /></span>
          <RmmIcon name="chevron-right" :size="20" class="text-(--text-3) transition-transform" :class="open.has(section.id) ? '-rotate-90' : 'rotate-90'" />
        </button>
      </h2>
      <div v-show="open.has(section.id)" :id="`${section.id}-body`" class="flex flex-col gap-3 pl-[52px] pr-5 pb-5 text-(--text-2)" data-test="doc-faq-body">
        <UserDocBlocks :blocks="section.blocks" />
      </div>
    </section>
  </div>
</template>
