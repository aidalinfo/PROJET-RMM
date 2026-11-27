<script setup lang="ts">
definePageMeta({ layout: 'auth' })

const { t } = useI18n()
useHead({ title: () => t('auth.sent.title') })
</script>

<template>
  <span class="size-[52px] rounded-(--radius) bg-(--ok-soft) text-(--ok) grid place-items-center">
    <RmmIcon name="mark-email-read" :size="28" />
  </span>
  <AuthHeading :title="$t('auth.sent.title')" :subtitle="$t('auth.sent.subtitle')" />
  <NuxtLink to="/login" class="rmm-btn rmm-btn--lg font-medium! no-underline hover:no-underline">{{ $t('auth.sent.back') }}</NuxtLink>
</template>
