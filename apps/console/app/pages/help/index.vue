<script setup lang="ts">
// Aide de la console (ADR 0016) : index des pages de @rmm/user-docs dans la langue de la console.
import { userDocIndex, userDocPath } from '~/utils/user-docs'

const { t, locale } = useI18n()

useBreadcrumbs(['nav.help'])
useHead({ title: () => t('help.title') })

const pages = computed(() => userDocIndex(locale.value))
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex flex-col gap-1.5">
      <h1 class="rmm-h1">{{ $t('help.title') }}</h1>
      <p class="m-0 text-(--text-2)">{{ $t('help.subtitle') }}</p>
    </div>
    <div class="grid gap-4 grid-cols-[repeat(auto-fill,minmax(300px,1fr))]">
      <NuxtLink v-for="page in pages" :key="page.slug" :to="userDocPath(page.slug)" class="rmm-card flex flex-col gap-1.5 px-5 py-4 text-(--text) no-underline hover:no-underline hover:border-(--accent)" :data-test="`help-page-${page.slug}`">
        <span class="font-semibold">{{ page.title }}</span>
        <span class="text-[13px] text-(--text-2) leading-relaxed">{{ page.summary }}</span>
      </NuxtLink>
    </div>
  </div>
</template>
