<script setup lang="ts">
// « Nouvelle organisation » (écart E2), au style des boîtes de dialogue de la maquette.
import { authClient } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'

const open = defineModel<boolean>('open', { default: false })
const { t } = useI18n()
const toast = useToast()
const { switchOrganization } = useConsole()

const name = ref('')
const slug = ref('')
const slugTouched = ref(false)
const pending = ref(false)
const error = ref<string | null>(null)

function slugify(value: string): string {
  return value
    .normalize('NFD')
    .replace(/[̀-ͯ]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 48)
}

watch(name, (v) => {
  if (!slugTouched.value) slug.value = slugify(v)
})

watch(open, (v) => {
  if (v) {
    name.value = ''
    slug.value = ''
    slugTouched.value = false
    error.value = null
  }
})

const valid = computed(() => name.value.trim().length > 0 && /^[a-z0-9]+(-[a-z0-9]+)*$/.test(slug.value))

async function submit() {
  if (!valid.value) return
  error.value = null
  pending.value = true
  try {
    const { data, error: err } = await authClient.organization.create({ name: name.value.trim(), slug: slug.value })
    if (err || !data) {
      error.value = t(authErrorKey(err))
      return
    }
    await switchOrganization(data.id)
    open.value = false
    toast.add({ title: t('org.create.done', { name: data.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await refreshNuxtData()
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <RmmModal
    v-model:open="open"
    icon="corporate-fare"
    :title="$t('org.create.title')"
    :description="$t('org.create.description')"
    :primary-label="$t('org.create.submit')"
    :primary-disabled="!valid || pending"
    @primary="submit"
  >
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('org.fields.name') }}</span>
      <input v-model="name" class="rmm-input" :placeholder="$t('org.fields.namePlaceholder')">
    </label>
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('org.fields.slug') }}</span>
      <input v-model="slug" class="rmm-input font-mono" @input="slugTouched = true">
      <span class="text-small text-(--text-3)">{{ $t('org.fields.slugHint') }}</span>
    </label>
    <FormError :message="error" />
  </RmmModal>
</template>
