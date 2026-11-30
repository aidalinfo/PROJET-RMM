<script setup lang="ts">
// Page de l'aide (ADR 0016) : sommaire des pages à gauche, page rendue par UserDocBlocks à droite.
import { userDoc, userDocIndex, userDocPath } from '~/utils/user-docs'

const { t, locale } = useI18n()
const route = useRoute()

const slug = computed(() => String(route.params.slug ?? ''))
const doc = computed(() => userDoc(locale.value, slug.value))
const pages = computed(() => userDocIndex(locale.value))

useBreadcrumbs(['nav.help'])
useHead({ title: () => doc.value?.title ?? t('help.title') })
</script>

<template>
  <div class="flex gap-10 items-start">
    <nav class="w-[220px] flex-none sticky top-24 flex flex-col gap-0.5" :aria-label="$t('help.pages')">
      <NuxtLink to="/help" class="px-3 py-2 text-[13px] text-(--text-2) no-underline hover:no-underline hover:text-(--text)">{{ $t('help.title') }}</NuxtLink>
      <NuxtLink
        v-for="page in pages"
        :key="page.slug"
        :to="userDocPath(page.slug)"
        class="px-3 py-2 rounded-(--radius-sm) text-[13.5px] no-underline hover:no-underline"
        :class="page.slug === slug ? 'bg-(--surface-2) text-(--text) font-semibold' : 'text-(--text-2) hover:text-(--text)'"
        :data-test="`help-nav-${page.slug}`"
      >
        {{ page.title }}
      </NuxtLink>
    </nav>
    <article v-if="doc" class="flex-1 min-w-0 max-w-[820px] flex flex-col gap-4" data-test="help-article">
      <h1 class="rmm-h1">{{ doc.title }}</h1>
      <UserDocBlocks :blocks="doc.blocks" />
    </article>
    <div v-else class="flex-1 rmm-card px-5 py-16 text-center text-(--text-2)" data-test="help-not-found">
      {{ $t('help.notFound') }}
      <NuxtLink to="/help" class="ml-2">{{ $t('help.back') }}</NuxtLink>
    </div>
  </div>
</template>
