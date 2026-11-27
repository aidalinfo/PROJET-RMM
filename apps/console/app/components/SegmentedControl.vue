<script setup lang="ts">
// Segments de la maquette (fond --surface-2, segment actif sur --surface avec ombre légère).
const model = defineModel<string>({ required: true })
defineProps<{ options: { value: string; label: string; icon?: string }[] }>()
</script>

<template>
  <div class="flex gap-0.5 p-[3px] rounded-[calc(var(--radius-sm)+3px)] bg-(--surface-2)" role="radiogroup">
    <button
      v-for="o in options"
      :key="o.value"
      type="button"
      role="radio"
      :aria-checked="model === o.value"
      class="flex items-center gap-1.5 h-8 px-3.5 rounded-(--radius-sm) font-medium cursor-pointer"
      :class="model === o.value ? 'bg-(--surface) text-(--text) shadow-[0_1px_2px_oklch(0_0_0/.08)]' : 'bg-transparent text-(--text-2)'"
      @click="model = o.value"
    >
      <RmmIcon v-if="o.icon" :name="o.icon" :size="17" />{{ o.label }}
    </button>
  </div>
</template>
