<script setup lang="ts">
defineProps<{ title: string; subtitle?: string }>()
</script>

<template>
  <div class="flex flex-col gap-2">
    <h1 class="rmm-h1">{{ title }}</h1>
    <p v-if="subtitle" class="m-0 text-(--text-2)">{{ subtitle }}</p>
  </div>
</template>
