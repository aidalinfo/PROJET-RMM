<script setup lang="ts">
// Message d'erreur sous un formulaire (état absent de la maquette : écart E28).
defineProps<{ message: string | null }>()
</script>

<template>
  <div v-if="message" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-[13px]">
    <RmmIcon name="error" :size="18" class="text-(--err)" />
    <span>{{ message }}</span>
  </div>
</template>
