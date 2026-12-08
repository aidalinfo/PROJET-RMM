<script setup lang="ts">
// Paramètres › Profil : nom, adresse (lecture seule), et préférences (langue, thème) de la maquette.
import { authClient } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'

const { t, locale, setLocale } = useI18n()
const toast = useToast()
const colorMode = useColorMode()
const { user } = useConsole()

useBreadcrumbs(['nav.settings', 'settings.nav.profile'])
useHead({ title: () => t('settings.nav.profile') })

const name = ref(user.value?.name ?? '')
watch(user, (u) => {
  if (u && !name.value) name.value = u.name
})
const pending = ref(false)
const error = ref<string | null>(null)

const language = computed({
  get: () => locale.value,
  set: (v: string) => setLocale(v as 'fr' | 'en'),
})
const theme = computed({
  get: () => (colorMode.value === 'dark' ? 'dark' : 'light'),
  set: (v: string) => {
    colorMode.preference = v
  },
})

async function save() {
  error.value = null
  pending.value = true
  try {
    const { error: err } = await authClient.updateUser({ name: name.value.trim() })
    if (err) {
      error.value = t(authErrorKey(err))
      return
    }
    toast.add({ title: t('settings.saved'), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } finally {
    pending.value = false
  }
}

function cancel() {
  name.value = user.value?.name ?? ''
}
</script>

<template>
  <SettingsShell>
    <SettingsCard :title="$t('settings.profile.title')" :description="$t('settings.profile.description')">
      <div class="pt-3 pb-4 flex flex-col gap-5">
        <div class="flex items-center gap-4">
          <div class="size-16 flex-none rounded-full bg-(--accent-soft) text-(--accent-strong) grid place-items-center font-semibold text-[22px]">{{ initials(name || user?.name) }}</div>
        </div>
        <div class="grid grid-cols-[repeat(auto-fit,minmax(240px,1fr))] gap-4">
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('auth.fields.name') }}</span>
            <input v-model="name" class="rmm-input" autocomplete="name">
          </label>
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('auth.fields.email') }}</span>
            <input :value="user?.email" type="email" disabled class="rmm-input opacity-70">
          </label>
        </div>
        <FormError :message="error" />
      </div>
    </SettingsCard>
    <SettingsCard :title="$t('settings.preferences.title')" :description="$t('settings.preferences.description')">
      <SettingsRow first :label="$t('settings.preferences.language')" :description="$t('settings.preferences.languageHint')">
        <select v-model="language" class="rmm-input w-auto! min-w-[220px] h-[38px]! cursor-pointer">
          <option value="fr">{{ $t('languages.fr') }}</option>
          <option value="en">{{ $t('languages.en') }}</option>
        </select>
      </SettingsRow>
      <SettingsRow :label="$t('settings.preferences.theme')" :description="$t('settings.preferences.themeHint')">
        <SegmentedControl v-model="theme" :options="[{ value: 'light', label: $t('settings.preferences.light'), icon: 'light-mode' }, { value: 'dark', label: $t('settings.preferences.dark'), icon: 'dark-mode' }]" />
      </SettingsRow>
    </SettingsCard>
    <div class="flex justify-end gap-2.5">
      <button type="button" class="rmm-btn" @click="cancel">{{ $t('common.cancel') }}</button>
      <button type="button" class="rmm-btn rmm-btn--primary" :disabled="pending || !name.trim()" @click="save">{{ $t('settings.saveChanges') }}</button>
    </div>
  </SettingsShell>
</template>
