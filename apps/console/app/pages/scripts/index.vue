<script setup lang="ts">
// Bibliothèque de scripts (lot 2) ; « Lancer » ouvre le formulaire d'exécution avec le script choisi.
import type { Schemas } from '@rmm/api-client'

import ExecutionsTabs from '~/components/ExecutionsTabs.vue'
import ScriptLibrary from '~/components/ScriptLibrary.vue'
import { executionLink } from '~/utils/execution-route'

const { t } = useI18n()
useBreadcrumbs(['nav.executions', 'scripts.title'])
useHead({ title: () => t('scripts.title') })

const library = ref<InstanceType<typeof ScriptLibrary> | null>(null)

async function run(script: Schemas['ScriptDto']) {
  await navigateTo(executionLink([], script.id))
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="rmm-page-head" data-test="page-head">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('scripts.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('scripts.subtitle') }}</p>
      </div>
      <!-- Bouton principal en haut à droite (#125) : il ouvre le formulaire de la bibliothèque. -->
      <button v-if="library?.canManage" type="button" class="rmm-btn rmm-btn--primary" data-test="new-script" @click="library?.openNew()">
        <RmmIcon name="add" :size="18" />{{ $t('scripts.new') }}
      </button>
    </div>
    <ExecutionsTabs active="library" />
    <ScriptLibrary ref="library" new-in-header @run="run" />
  </div>
</template>
