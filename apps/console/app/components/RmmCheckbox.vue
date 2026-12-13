<script setup lang="ts">
// Case à cocher de 18 px de la maquette (tableaux), avec un état intermédiaire ; zone d'appui de 44 px
// sous 960 px (`rmm-checkbox`, main.css).
defineProps<{ checked: boolean; indeterminate?: boolean; label: string }>()
const emit = defineEmits<{ toggle: [] }>()
</script>

<template>
  <button
    type="button"
    role="checkbox"
    :aria-checked="indeterminate ? 'mixed' : checked"
    :aria-label="label"
    class="rmm-checkbox size-[18px] grid place-items-center rounded-[5px] border-[1.5px] cursor-pointer text-(--accent-ink)"
    :class="checked || indeterminate ? 'bg-(--accent) border-(--accent)' : 'bg-transparent border-(--text-3)'"
    @click.stop="emit('toggle')"
  >
    <RmmIcon v-if="checked || indeterminate" :name="indeterminate && !checked ? 'remove' : 'check'" :size="14" />
  </button>
</template>
