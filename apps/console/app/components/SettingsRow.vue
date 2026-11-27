<script setup lang="ts">
defineProps<{ label: string; description?: string; icon?: string; first?: boolean }>()
</script>

<template>
  <div class="flex items-center gap-4 py-4 flex-wrap" :class="first ? '' : 'border-t border-(--border)'">
    <span v-if="icon" class="size-[38px] flex-none rounded-(--radius-sm) bg-(--surface-2) text-(--text-2) grid place-items-center"><RmmIcon :name="icon" /></span>
    <div class="flex-[1_1_240px] min-w-0 flex flex-col gap-0.5">
      <span class="flex items-center gap-2 flex-wrap font-medium">{{ label }}<slot name="badge" /></span>
      <span v-if="description" class="text-[13px] text-(--text-2)">{{ description }}</span>
    </div>
    <slot />
  </div>
</template>
