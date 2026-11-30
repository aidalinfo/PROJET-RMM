<script setup lang="ts">
// Page de l'aide (ADR 0016, maquette « Aide ») : pages groupées par rubrique à gauche, page en étapes ou
// repliable au centre, « Sur cette page » à droite avec la section lue, page précédente et suivante.
import { plainText, USER_DOC_GROUPS, USER_DOC_META, USER_DOC_PAGES, type UserDocSlug } from '@rmm/user-docs'

import { readMinutes, userDoc, userDocIndex, userDocPath, userDocSections } from '~/utils/user-docs'

const { t, locale } = useI18n()
const route = useRoute()
const version = useRuntimeConfig().public.appVersion

const slug = computed(() => String(route.params.slug ?? ''))
const doc = computed(() => userDoc(locale.value, slug.value))
const meta = computed(() => (doc.value ? USER_DOC_META[slug.value as UserDocSlug] : null))
const parts = computed(() => (doc.value ? userDocSections(doc.value) : { intro: [], sections: [] }))
const pages = computed(() => userDocIndex(locale.value))
const groups = computed(() => USER_DOC_GROUPS.map((group) => ({ group, pages: pages.value.filter((p) => USER_DOC_META[p.slug].group === group) })))

const position = computed(() => (USER_DOC_PAGES as readonly string[]).indexOf(slug.value))
const prev = computed(() => (position.value > 0 ? pages.value[position.value - 1] : undefined))
const next = computed(() => (position.value >= 0 ? pages.value[position.value + 1] : undefined))

const toc = computed(() => parts.value.sections.map((s) => ({ id: s.id, title: plainText(s.title) })))
const hash = computed(() => decodeURIComponent(route.hash.replace(/^#/, '')) || null)

// Section lue : le dernier titre passé sous l'en-tête. C'est la fenêtre qui défile (layout par défaut).
const active = ref<string | null>(null)
function spy() {
  const headings = document.querySelectorAll<HTMLElement>('[data-help-section]')
  let current: string | null = headings[0]?.id ?? null
  for (const h of headings) if (h.getBoundingClientRect().top < 140) current = h.id
  if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) current = headings[headings.length - 1]?.id ?? current
  active.value = current
}
onMounted(() => {
  window.addEventListener('scroll', spy, { passive: true })
  spy()
})
onBeforeUnmount(() => window.removeEventListener('scroll', spy))
watch([slug, hash], () => nextTick(spy))

useBreadcrumbs(['nav.help'])
useHead({ title: () => doc.value?.title ?? t('help.title') })
</script>

<template>
  <div class="grid gap-8 xl:gap-12 items-start grid-cols-1 md:grid-cols-[200px_minmax(0,1fr)] xl:grid-cols-[200px_minmax(0,1fr)_180px] max-w-[1260px] mx-auto w-full">
    <nav class="hidden md:flex sticky top-24 flex-col gap-[18px]" :aria-label="$t('help.pages')">
      <div v-for="g in groups" :key="g.group" class="flex flex-col gap-0.5">
        <span class="px-2.5 pb-1.5 text-[11px] font-semibold tracking-[.08em] uppercase text-(--text-3)">{{ $t(`help.groups.${g.group}`) }}</span>
        <NuxtLink
          v-for="page in g.pages"
          :key="page.slug"
          :to="userDocPath(page.slug)"
          class="flex items-center gap-2.5 min-h-8 px-2.5 py-1.5 rounded-(--radius-sm) text-[13px] no-underline hover:no-underline"
          :class="page.slug === slug ? 'bg-(--accent-soft) text-(--accent) font-semibold' : 'text-(--text-2) hover:text-(--text)'"
          :data-test="`help-nav-${page.slug}`"
        >
          <RmmIcon :name="USER_DOC_META[page.slug].icon" :size="18" />{{ page.title }}
        </NuxtLink>
      </div>
    </nav>

    <article v-if="doc && meta" class="min-w-0 max-w-[760px] flex flex-col gap-8" data-test="help-article">
      <div class="flex flex-col gap-2.5">
        <h1 class="m-0 text-[30px] font-semibold tracking-[-0.025em] leading-tight">{{ doc.title }}</h1>
        <p class="m-0 text-[15px] text-(--text-2)">{{ doc.summary }}</p>
        <div class="flex flex-wrap gap-4 text-xs text-(--text-3)">
          <span class="flex items-center gap-1.5"><RmmIcon name="schedule" :size="16" />{{ $t('help.readTime', { n: readMinutes(doc) }) }}</span>
          <span class="flex items-center gap-1.5" data-test="help-version"><RmmIcon name="verified" :size="16" />{{ $t('help.verifiedFor', { version }) }}</span>
        </div>
      </div>

      <div v-if="parts.intro.length" class="flex flex-col gap-4"><UserDocBlocks :blocks="parts.intro" /></div>
      <UserDocSections :sections="parts.sections" :layout="meta.layout" :open-id="hash" />

      <div class="grid grid-cols-2 gap-3 pt-2">
        <div>
          <NuxtLink v-if="prev" :to="userDocPath(prev.slug)" class="rmm-card flex flex-col items-start gap-0.5 px-4 py-3.5 text-(--text) no-underline hover:no-underline hover:border-(--accent)" data-test="help-prev">
            <span class="text-xs text-(--text-3)">← {{ $t('help.previous') }}</span><span class="font-semibold">{{ prev.title }}</span>
          </NuxtLink>
        </div>
        <div>
          <NuxtLink v-if="next" :to="userDocPath(next.slug)" class="rmm-card flex flex-col items-end gap-0.5 px-4 py-3.5 text-right text-(--text) no-underline hover:no-underline hover:border-(--accent)" data-test="help-next">
            <span class="text-xs text-(--text-3)">{{ $t('help.next') }} →</span><span class="font-semibold">{{ next.title }}</span>
          </NuxtLink>
        </div>
      </div>
    </article>
    <div v-else class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="help-not-found">
      {{ $t('help.notFound') }}
      <NuxtLink to="/help" class="ml-2">{{ $t('help.back') }}</NuxtLink>
    </div>

    <aside v-if="doc && toc.length" class="hidden xl:flex sticky top-24 flex-col gap-1" data-test="help-toc">
      <span class="pb-1.5 text-[11px] font-semibold tracking-[.08em] uppercase text-(--text-3)">{{ $t('help.onThisPage') }}</span>
      <NuxtLink
        v-for="item in toc"
        :key="item.id"
        :to="userDocPath(slug, item.id)"
        class="py-1.5 pl-3 border-l-2 text-[13px] leading-snug no-underline hover:no-underline"
        :class="(active ?? toc[0]?.id) === item.id ? 'border-(--accent) text-(--text)' : 'border-(--border) text-(--text-2) hover:text-(--text)'"
      >
        {{ item.title }}
      </NuxtLink>
    </aside>
  </div>
</template>
