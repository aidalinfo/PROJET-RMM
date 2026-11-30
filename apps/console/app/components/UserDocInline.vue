<script setup lang="ts">
// Texte d'une page de l'aide (ADR 0016) : texte, `code`, gras et liens déjà filtrés par le lecteur du
// paquet @rmm/user-docs. Chaque nœud devient un élément Vue : aucun HTML n'est interprété.
import type { Inline } from '@rmm/user-docs'

import { userDocPath } from '~/utils/user-docs'

defineProps<{ nodes: readonly Inline[] }>()
</script>

<template>
  <template v-for="(node, i) in nodes" :key="i">
    <template v-if="node.type === 'text'">{{ node.text }}</template>
    <code v-else-if="node.type === 'code'" class="px-1 py-px rounded-[4px] bg-(--surface-2) font-mono text-[0.9em] break-words">{{ node.text }}</code>
    <strong v-else-if="node.type === 'strong'" class="font-semibold"><UserDocInline :nodes="node.children" /></strong>
    <NuxtLink v-else-if="node.target.kind === 'page'" :to="userDocPath(node.target.slug, node.target.anchor)"><UserDocInline :nodes="node.children" /></NuxtLink>
    <a v-else-if="node.target.kind === 'anchor'" :href="`#${node.target.anchor}`"><UserDocInline :nodes="node.children" /></a>
    <a v-else :href="node.target.url" target="_blank" rel="noopener noreferrer"><UserDocInline :nodes="node.children" /></a>
  </template>
</template>
