<script setup lang="ts">
// Accueil : la console ouvre sur « Appareils » (maquette §3.5). Une organisation créée par inscription libre
// passe par l'écran de démarrage, qui mène aux appareils dès qu'une machine est enrôlée (ADR 0035).
import { isSelfServiceOrganization } from '#shared/signup'

import { authClient } from '~/utils/auth-client'

const { data: organization } = await authClient.organization.getFullOrganization()
let selfService = isSelfServiceOrganization((organization as { metadata?: unknown } | null)?.metadata)
if (!organization) {
  // Compte de l'inscription libre dont l'organisation reste à créer (404 pour tout autre compte).
  selfService = await $fetch('/api/console/signup').then(() => true, () => false)
}
await navigateTo(selfService ? '/demarrage' : '/devices', { replace: true })
</script>

<template>
  <div />
</template>
