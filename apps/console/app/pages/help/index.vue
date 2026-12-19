<script setup lang="ts">
// Accueil de l'aide (ADR 0016, maquette « Aide ») : recherche dans les pages de la langue de la console,
// parcours d'installation (avant de commencer, puis un guide par système) et pages de gestion avec
// l'accès direct à leurs sections.
import { plainText, USER_DOC_META, type UserDocSlug } from '@rmm/user-docs'

import { searchUserDocs, userDoc, userDocIndex, userDocPath, userDocSections } from '~/utils/user-docs'

const { t, locale } = useI18n()
const version = useRuntimeConfig().public.appVersion
const about = computed(() => aboutLinks(useRuntimeConfig().public.repositoryUrl as string | undefined))

useBreadcrumbs(['nav.help'])
useHead({ title: () => t('help.title') })

const pages = computed(() => userDocIndex(locale.value))
const start = computed(() => pages.value.filter((p) => USER_DOC_META[p.slug].group === 'start'))
const install = computed(() => pages.value.filter((p) => USER_DOC_META[p.slug].group === 'install'))
const manage = computed(() =>
  pages.value
    .filter((p) => USER_DOC_META[p.slug].group === 'manage')
    .map((p) => ({ ...p, sections: userDocSections(userDoc(locale.value, p.slug)!).sections.map((s) => ({ id: s.id, title: plainText(s.title) })) })),
)

const query = ref('')
const results = computed(() => searchUserDocs(locale.value, query.value))
const searching = computed(() => query.value.trim() !== '')

// « / » place le curseur dans la recherche, sauf pendant une saisie.
const search = ref<HTMLInputElement | null>(null)
function onKey(e: KeyboardEvent) {
  const target = e.target as HTMLElement | null
  if (e.key !== '/' || target?.closest('input, textarea, [contenteditable="true"]')) return
  e.preventDefault()
  search.value?.focus()
}
onMounted(() => window.addEventListener('keydown', onKey))
onBeforeUnmount(() => window.removeEventListener('keydown', onKey))

const icon = (slug: UserDocSlug) => USER_DOC_META[slug].icon
</script>

<template>
  <div class="max-w-read mx-auto w-full flex flex-col gap-9">
    <div class="flex flex-col gap-[18px]">
      <div class="flex flex-wrap items-end justify-between gap-4">
        <div class="flex flex-col gap-1.5">
          <h1 class="rmm-h1">{{ $t('help.title') }}</h1>
          <p class="m-0 max-w-[620px] text-(--text-2)">{{ $t('help.subtitle') }}</p>
        </div>
        <span class="inline-flex items-center gap-1.5 h-[26px] px-2.5 rounded-full border border-(--border) bg-(--surface) text-small text-(--text-2)" data-test="help-version">
          <span class="size-1.5 rounded-full bg-(--ok)" />{{ $t('help.forVersion') }} <span class="font-mono">{{ version }}</span>
        </span>
      </div>
      <label class="flex items-center gap-2.5 h-12 px-4 rounded-(--radius) border border-(--border) bg-(--surface) shadow-(--shadow) dark:shadow-none focus-within:border-(--accent)">
        <RmmIcon name="search" :size="22" class="text-(--text-3)" />
        <input
          ref="search"
          v-model="query"
          type="search"
          :aria-label="$t('help.search')"
          :placeholder="$t('help.searchPlaceholder')"
          class="flex-1 min-w-0 border-none outline-none bg-transparent text-lead text-(--text)"
          data-test="help-search"
        >
        <button v-if="searching" type="button" class="grid place-items-center border-none bg-transparent text-(--text-3) cursor-pointer" :title="$t('help.clearSearch')" :aria-label="$t('help.clearSearch')" data-test="help-search-clear" @click="query = ''">
          <RmmIcon name="close" :size="20" />
        </button>
        <span v-else class="font-mono text-caption text-(--text-3) px-1.5 border border-(--border) rounded">/</span>
      </label>
    </div>

    <div v-if="searching" class="flex flex-col gap-2.5">
      <span class="text-ui text-(--text-2)" data-test="help-result-count">{{ results.length ? $t('help.results', { n: results.length }) : $t('help.noResults') }}</span>
      <div v-if="results.length" class="rmm-card overflow-hidden flex flex-col">
        <NuxtLink
          v-for="(hit, i) in results"
          :key="`${hit.slug}#${hit.anchor ?? ''}`"
          :to="userDocPath(hit.slug, hit.anchor)"
          class="flex items-center gap-3.5 px-[18px] py-3.5 text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)"
          :class="{ 'border-t border-(--border)': i > 0 }"
          data-test="help-result"
        >
          <RmmIcon :name="hit.icon" :size="20" class="text-(--text-3)" />
          <span class="flex-1 min-w-0 flex flex-col">
            <span class="font-medium">{{ hit.title }}</span>
            <span class="text-small text-(--text-2)">{{ hit.anchor ? hit.page : $t('help.page') }}</span>
          </span>
          <RmmIcon name="arrow-forward" :size="18" class="text-(--text-3)" />
        </NuxtLink>
      </div>
    </div>

    <template v-else>
      <!-- Parcours d'installation : l'étape 1, puis l'étape 2 annoncée une seule fois au-dessus des guides
           par système (#125), au lieu d'un « Étape 2 » sur chaque carte. -->
      <section class="flex flex-col gap-3.5">
        <h2 class="m-0 text-small font-semibold tracking-[.08em] uppercase text-(--text-3)">{{ $t('help.installTitle') }}</h2>
        <div class="grid gap-3 grid-cols-[repeat(auto-fit,minmax(220px,1fr))]">
          <NuxtLink
            v-for="page in start"
            :key="page.slug"
            :to="userDocPath(page.slug)"
            class="flex flex-col gap-3.5 p-5 rounded-(--radius) border border-(--accent-soft) bg-(--accent-soft) text-(--text) no-underline hover:no-underline hover:border-(--accent)"
            :data-test="`help-page-${page.slug}`"
          >
            <span class="flex items-center justify-between">
              <RmmIcon :name="icon(page.slug)" :size="24" class="text-(--accent-strong)" />
              <span class="text-caption font-semibold tracking-[.06em] uppercase text-(--accent-strong)">{{ $t('help.step', { n: 1 }) }}</span>
            </span>
            <span class="flex flex-col gap-1">
              <span class="font-semibold text-lead">{{ page.title }}</span>
              <span class="text-ui text-(--text-2) line-clamp-3">{{ page.summary }}</span>
            </span>
          </NuxtLink>
        </div>
        <span class="mt-2 text-caption font-semibold tracking-[.06em] uppercase text-(--text-3)" data-test="help-step-2">{{ $t('help.stepBySystem', { n: 2 }) }}</span>
        <div class="grid gap-3 grid-cols-[repeat(auto-fit,minmax(220px,1fr))]">
          <NuxtLink
            v-for="page in install"
            :key="page.slug"
            :to="userDocPath(page.slug)"
            class="rmm-card flex flex-col gap-3.5 p-5 text-(--text) no-underline hover:no-underline hover:border-(--accent)"
            :data-test="`help-page-${page.slug}`"
          >
            <RmmIcon :name="icon(page.slug)" :size="24" />
            <span class="flex flex-col gap-1">
              <span class="font-semibold text-lead">{{ page.title }}</span>
              <span class="text-ui text-(--text-2) line-clamp-3">{{ page.summary }}</span>
            </span>
            <span v-if="USER_DOC_META[page.slug].tags" class="flex flex-wrap gap-1.5 mt-auto">
              <span v-for="tag in USER_DOC_META[page.slug].tags" :key="tag" class="inline-flex items-center h-[22px] px-2 rounded-md bg-(--surface-2) font-mono text-caption text-(--text-2)">{{ tag }}</span>
            </span>
          </NuxtLink>
        </div>
      </section>

      <section class="grid gap-3 grid-cols-[repeat(auto-fit,minmax(320px,1fr))]">
        <div v-for="page in manage" :key="page.slug" class="rmm-card overflow-hidden flex flex-col">
          <NuxtLink :to="userDocPath(page.slug)" class="flex items-center gap-3 px-5 py-[18px] text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)" :data-test="`help-page-${page.slug}`">
            <span class="size-9 grid place-items-center rounded-(--radius-sm) bg-(--surface-2)"><RmmIcon :name="icon(page.slug)" :size="20" /></span>
            <span class="flex-1 min-w-0 flex flex-col">
              <span class="font-semibold text-lead">{{ page.title }}</span>
              <span class="text-ui text-(--text-2) line-clamp-2">{{ page.summary }}</span>
            </span>
            <RmmIcon name="arrow-forward" :size="18" class="text-(--text-3)" />
          </NuxtLink>
          <NuxtLink
            v-for="section in page.sections"
            :key="section.id"
            :to="userDocPath(page.slug, section.id)"
            class="flex items-center gap-2.5 px-5 py-[11px] border-t border-(--border) text-ui text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)"
            data-test="help-section-link"
          >
            <RmmIcon :name="USER_DOC_META[page.slug].layout === 'faq' ? 'help' : 'subdirectory-arrow-right'" :size="16" class="text-(--text-3)" />
            <span class="flex-1">{{ section.title }}</span>
          </NuxtLink>
        </div>
      </section>
    </template>

    <!-- Mention du logiciel libre (issue #254) : licence et garanties, politique de sécurité. -->
    <p class="m-0 text-ui text-(--text-2)" data-test="help-about">
      {{ $t('help.about.text') }}
      <a href="/LICENSE.txt" target="_blank" rel="noopener" data-test="help-about-license-local">{{ $t('help.about.license') }}</a>
      <template v-if="about">
        (<a :href="about.license" target="_blank" rel="noopener noreferrer" data-test="help-about-license">{{ $t('help.about.repository') }}</a>)
      </template>.
      {{ $t('help.about.securityIntro') }}
      <a v-if="about" :href="about.security" target="_blank" rel="noopener noreferrer" data-test="help-about-security">{{ $t('help.about.security') }}</a>
      <span v-else>{{ $t('help.about.security') }}</span>.
    </p>
  </div>
</template>
