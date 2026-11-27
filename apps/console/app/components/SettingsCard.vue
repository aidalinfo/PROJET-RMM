<script setup lang="ts">
defineProps<{ title: string; description?: string }>()
</script>

<template>
  <section class="rmm-card">
    <div class="flex items-start justify-between gap-4 px-6 pt-[22px] pb-1">
      <div class="flex flex-col gap-1">
        <h2 class="rmm-h2">{{ title }}</h2>
        <p v-if="description" class="m-0 text-[13px] text-(--text-2)">{{ description }}</p>
      </div>
      <slot name="action" />
    </div>
    <div class="px-6 pt-1 pb-2">
      <slot />
    </div>
  </section>
</template>
