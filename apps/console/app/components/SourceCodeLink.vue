<script setup lang="ts">
// « Code source (AGPL-3.0) » (issues #257, § 13) : lien vers le source exact de ce qui tourne, son archive et les
// instructions de construction. Les adresses viennent de la seule configuration (utils/source-code.ts) : jamais
// de dépôt par défaut. Sans lien possible, on affiche le commit exact ou un message clair, jamais un lien inventé.
import { computed } from 'vue'

import { buildSourceLinks, type SourcePublicConfig, type SourceTarget } from '~/utils/source-code'

const props = withDefaults(defineProps<{ target?: SourceTarget; tone?: 'page' | 'side' }>(), { target: 'windows', tone: 'page' })

const config = useRuntimeConfig().public
const links = computed(() => buildSourceLinks(config.source as SourcePublicConfig | undefined, props.target))
const shortCommit = computed(() => links.value.commit?.slice(0, 12) ?? '')
</script>

<template>
  <p :class="tone === 'side' ? 'm-0 flex flex-wrap items-center gap-x-1.5 text-caption text-(--side-text)/85' : 'm-0 flex flex-wrap items-center gap-x-1.5 text-small text-(--text-3)'" data-test="source-code" :data-state="links.state">
    <template v-if="links.tree">
      <a :href="links.tree" target="_blank" rel="noopener" class="underline-offset-2 hover:underline" data-test="source-code-tree">{{ $t('sourceCode.link') }}</a>
      <span aria-hidden="true">·</span>
      <span v-if="links.tag" data-test="source-code-tag">{{ $t('sourceCode.version', { tag: links.tag }) }}</span>
      <span v-if="links.tag && links.commit" aria-hidden="true">·</span>
      <span v-if="links.commit" :title="links.commit" data-test="source-code-commit">{{ $t('sourceCode.commit', { commit: shortCommit }) }}</span>
      <span aria-hidden="true">·</span>
      <a :href="links.archive!" target="_blank" rel="noopener" class="underline-offset-2 hover:underline" data-test="source-code-archive">{{ $t('sourceCode.archive') }}</a>
      <span aria-hidden="true">·</span>
      <a :href="links.build!" target="_blank" rel="noopener" class="underline-offset-2 hover:underline" data-test="source-code-build">{{ $t('sourceCode.build') }}</a>
    </template>
    <template v-else>
      <span>{{ $t('sourceCode.label') }}</span>
      <span v-if="links.commit" :title="links.commit" data-test="source-code-commit">{{ $t('sourceCode.commit', { commit: links.commit }) }}</span>
      <span data-test="source-code-message">{{ $t(links.state === 'unidentified' ? 'sourceCode.unidentified' : 'sourceCode.notConfigured') }}</span>
    </template>
  </p>
</template>
