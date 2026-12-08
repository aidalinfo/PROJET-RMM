<script setup lang="ts">
// Pastille d'initiales (avatar d'un utilisateur, logo d'une organisation sans image). Ses initiales sont un
// signe, pas du texte de lecture : leur taille suit le diamètre (40 %, arbitrage du brandbook, #121) et reste
// hors de l'échelle de texte. Couleurs, bordure et arrondi restent à l'appelant (classes posées sur le composant).
import { computed } from 'vue'

const props = withDefaults(defineProps<{ size?: number }>(), { size: 64 })

/** Taille des initiales : 40 % du diamètre, arrondie au pixel. */
const style = computed(() => ({ width: `${props.size}px`, height: `${props.size}px`, fontSize: `${Math.round(props.size * 0.4)}px` }))
</script>

<template>
  <div class="flex-none grid place-items-center font-semibold leading-none" :style="style" data-test="avatar"><slot /></div>
</template>
