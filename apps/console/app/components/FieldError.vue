<script setup lang="ts">
// Message d'erreur sous un champ (validation de la console, pas la bulle du navigateur, #125). Le champ le
// cite par `aria-describedby="<id>"` et porte `aria-invalid="true"` tant que le message est affiché.
defineProps<{ id: string; message: string | null | undefined }>()
</script>

<template>
  <span v-if="message" :id="id" class="rmm-field-error" :data-test="id"><RmmIcon name="error" :size="16" />{{ message }}</span>
</template>
