<script setup lang="ts">
// Étapes d'un assistant : pastille numérotée (coche une fois franchie), libellé, trait de liaison.
// Une étape déjà atteinte se rouvre d'un clic tant que `reachable` l'autorise.
const props = defineProps<{
  steps: readonly string[]
  current: number
  /** Dernière étape que l'on peut rouvrir d'un clic (par défaut : l'étape courante). */
  reachable?: number
}>()
const emit = defineEmits<{ select: [index: number] }>()

const limit = computed(() => props.reachable ?? props.current)
</script>

<template>
  <ol class="flex items-start justify-center m-0 p-0 list-none" data-test="stepper">
    <li v-for="(label, i) in steps" :key="i" class="flex items-start" :class="i < steps.length - 1 ? 'flex-1 max-w-[220px]' : ''">
      <button
        type="button"
        class="flex flex-col items-center gap-1.5 min-w-[84px] bg-transparent border-0 p-0"
        :class="i <= limit && i !== current ? 'cursor-pointer group' : 'cursor-default'"
        :disabled="i > limit || i === current"
        :aria-current="i === current ? 'step' : undefined"
        :data-step="i"
        :data-state="i < current ? 'done' : i === current ? 'current' : 'todo'"
        @click="emit('select', i)"
      >
        <span
          class="size-8 grid place-items-center rounded-full text-ui font-semibold border transition-colors"
          :class="i < current ? 'bg-(--accent) border-(--accent) text-(--accent-ink) group-hover:opacity-85' : i === current ? 'bg-(--accent-soft) border-(--accent) text-(--accent-strong)' : 'bg-(--surface) border-(--border) text-(--text-3)'"
        >
          <RmmIcon v-if="i < current" name="check" filled :size="18" />
          <template v-else>{{ i + 1 }}</template>
        </span>
        <span class="text-small text-center leading-tight" :class="i === current ? 'font-semibold text-(--text)' : i < current ? 'text-(--text)' : 'text-(--text-3)'">{{ label }}</span>
      </button>
      <span v-if="i < steps.length - 1" aria-hidden="true" class="flex-1 h-px mt-4 -mx-4" :class="i < current ? 'bg-(--accent)' : 'bg-(--border)'" />
    </li>
  </ol>
</template>
