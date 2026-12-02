<script setup lang="ts">
// Page publique de téléchargement de l'agent Android, une par organisation (ADR 0027) : ouverte depuis le
// téléphone, sans compte. Elle propose l'APK courant (version, taille, SHA-256) et rappelle les étapes
// d'une installation hors Play Store. Protégée par un mot de passe, elle ne dit rien de l'APK avant qu'il
// soit donné. Elle ne donne jamais de jeton d'enrôlement : le technicien fournit le QR code d'enrôlement à
// part. Aucun appel avec la session éventuelle d'un membre (utils/download-page.ts), et l'identifiant de la
// page ne part pas en `Referer` vers un autre site.
import type { DownloadGrant, PublicApk } from '~/utils/download-page'
import { formatBytes } from '~/utils/parc-format'

definePageMeta({ layout: false })

const { t, locale, locales, setLocale } = useI18n()
const route = useRoute()
const { client, open } = usePublicDownload()

const slug = computed(() => String(route.params.slug ?? ''))
const state = ref<'pending' | 'ready' | 'not_found' | 'error'>('pending')
const passwordRequired = ref(false)
const apk = ref<PublicApk | null>(null)
const password = ref('')
const submitting = ref(false)
const failure = ref<string | null>(null)
const lastUrl = ref<string | null>(null)

useHead({
  title: () => t('downloadPage.public.title'),
  meta: [
    { name: 'robots', content: 'noindex, nofollow' },
    { name: 'referrer', content: 'no-referrer' },
  ],
})

async function load() {
  state.value = 'pending'
  const page = await client.page(slug.value)
  if (page.kind !== 'ok') {
    state.value = page.kind
    return
  }
  passwordRequired.value = page.passwordRequired
  apk.value = page.apk
  state.value = 'ready'
}
void load()

function failureText(grant: Exclude<DownloadGrant, { kind: 'ok' }>): string {
  switch (grant.kind) {
    case 'locked':
      return t('downloadPage.public.locked', { minutes: Math.max(1, Math.ceil(grant.retryAfterSecs / 60)) })
    case 'invalid_password':
    case 'password_required':
      return t('downloadPage.public.invalidPassword')
    case 'no_apk':
      return t('downloadPage.public.noApk')
    case 'not_found':
      return t('downloadPage.public.notFound')
    case 'error':
      return t('downloadPage.public.error')
  }
}

async function download() {
  if (submitting.value) return
  failure.value = null
  submitting.value = true
  try {
    const grant = await client.link(slug.value, passwordRequired.value ? password.value : undefined)
    if (grant.kind !== 'ok') {
      failure.value = failureText(grant)
      if (grant.kind === 'not_found') state.value = 'not_found'
      return
    }
    apk.value = grant.apk
    lastUrl.value = grant.url
    password.value = ''
    open(grant.url)
  } finally {
    submitting.value = false
  }
}

const steps = computed(() => [
  t('downloadPage.public.steps.unknownApps'),
  t('downloadPage.public.steps.playProtect'),
  t('downloadPage.public.steps.restricted'),
  t('downloadPage.public.steps.enroll'),
])
</script>

<template>
  <div class="min-h-screen bg-(--bg) text-(--text) flex justify-center px-4 py-8">
    <main class="w-full max-w-[520px] flex flex-col gap-6">
      <div class="flex items-center justify-between gap-3">
        <AppLogo />
        <div class="flex gap-1" role="group" :aria-label="$t('downloadPage.public.language')">
          <button
            v-for="l in locales"
            :key="l.code"
            type="button"
            class="rmm-btn"
            :aria-pressed="locale === l.code"
            :data-test="`lang-${l.code}`"
            @click="setLocale(l.code)"
          >
            {{ l.code.toUpperCase() }}
          </button>
        </div>
      </div>

      <div v-if="state === 'pending'" class="py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
      <div v-else-if="state === 'not_found'" role="alert" class="rmm-card px-5 py-10 text-center text-(--text-2)" data-test="download-not-found">
        {{ $t('downloadPage.public.notFound') }}
      </div>
      <div v-else-if="state === 'error'" role="alert" class="rmm-card px-5 py-10 text-center text-(--text-2)" data-test="download-error">
        {{ $t('downloadPage.public.error') }}
        <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
      </div>
      <template v-else>
        <section class="rmm-card px-5 py-5 flex flex-col gap-4">
          <div class="flex flex-col gap-1.5">
            <h1 class="rmm-h1 m-0">{{ $t('downloadPage.public.heading') }}</h1>
            <p class="m-0 text-(--text-2)">{{ $t('downloadPage.public.intro') }}</p>
          </div>

          <dl v-if="apk" class="m-0 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-[13px]" data-test="download-apk">
            <dt class="text-(--text-3)">{{ $t('downloadPage.public.version') }}</dt>
            <dd class="m-0" data-test="download-version">{{ apk.version }}</dd>
            <dt class="text-(--text-3)">{{ $t('downloadPage.public.size') }}</dt>
            <dd class="m-0">{{ formatBytes(apk.size_bytes, locale) }}</dd>
            <dt class="text-(--text-3)">{{ $t('downloadPage.public.sha256') }}</dt>
            <dd class="m-0 font-mono text-[11.5px] break-all select-all" data-test="download-sha256">{{ apk.sha256 }}</dd>
          </dl>
          <p v-else-if="!passwordRequired" role="status" class="m-0 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-[13px]" data-test="download-no-apk">
            {{ $t('downloadPage.public.noApk') }}
          </p>

          <form v-if="passwordRequired || apk" class="flex flex-col gap-3" @submit.prevent="download">
            <label v-if="passwordRequired" class="flex flex-col gap-1.5">
              <span class="rmm-label">{{ $t('downloadPage.public.password') }}</span>
              <input
                v-model="password"
                type="password"
                required
                autocomplete="current-password"
                class="rmm-input rmm-input--lg"
                data-test="download-password"
              >
              <span class="text-xs text-(--text-3)">{{ $t('downloadPage.public.passwordHelp') }}</span>
            </label>
            <FormError :message="failure" />
            <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg" :disabled="submitting" data-test="download-submit">
              {{ submitting ? $t('common.loading') : $t('downloadPage.public.download') }}
            </button>
            <p v-if="lastUrl" class="m-0 text-xs text-(--text-3)" data-test="download-started">
              {{ $t('downloadPage.public.started') }}
              <a :href="lastUrl" rel="noreferrer" data-test="download-again">{{ $t('downloadPage.public.again') }}</a>
            </p>
          </form>
        </section>

        <section class="rmm-card px-5 py-5 flex flex-col gap-3" data-test="download-steps">
          <h2 class="m-0 text-[15px] font-semibold">{{ $t('downloadPage.public.stepsTitle') }}</h2>
          <ol class="m-0 pl-5 flex flex-col gap-2 text-[13px] text-(--text-2)">
            <li v-for="(step, i) in steps" :key="i">{{ step }}</li>
          </ol>
          <p class="m-0 text-xs text-(--text-3)">{{ $t('downloadPage.public.integrity') }}</p>
        </section>
      </template>
    </main>
  </div>
</template>
