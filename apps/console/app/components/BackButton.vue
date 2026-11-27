<script setup lang="ts">
defineProps<{ to: string }>()
</script>

<template>
  <NuxtLink :to="to" class="self-start flex items-center gap-1.5 p-0 text-(--text-2) no-underline hover:no-underline">
    <RmmIcon name="arrow-back" :size="18" />{{ $t('common.back') }}
  </NuxtLink>
</template>
