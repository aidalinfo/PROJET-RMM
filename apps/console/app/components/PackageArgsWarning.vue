<script setup lang="ts">
// Avertissement non bloquant : les arguments d'un paquet EXE reprennent le nom de l'installeur (#339).
import { argsRepeatInstaller, type PackageKind } from '~/utils/packages'

const props = defineProps<{ kind: PackageKind; args: string; fileName?: string | null }>()
const shown = computed(() => argsRepeatInstaller(props, props.fileName))
</script>

<template>
  <div v-if="shown" role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="args-file-name">
    <RmmIcon name="warning" :size="18" class="text-(--warn)" />
    <span>{{ $t('packages.version.argsFileName') }}</span>
  </div>
</template>
