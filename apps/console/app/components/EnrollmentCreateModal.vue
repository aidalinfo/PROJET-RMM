<script setup lang="ts">
// « Ajouter un appareil » (maquette §3.5, écart E20 ; CDC S5, lot 7) : création d'un jeton
// d'enrôlement à durée et nombre d'usages limités, rattaché à un groupe. Le secret n'est rendu
// qu'une fois par l'API : il est affiché une seule fois ici, avec le téléchargement de l'agent et la
// commande d'installation du système choisi (AgentInstallPanel, ADR 0015), et oublié à la fermeture
// de la boîte (jamais dans l'URL, un toast ou un état partagé).
// Android (lot 13, ADR 0020) est un système de la liste « Système du poste » : même jeton, puis les QR
// codes du téléchargement de l'application et de l'enrôlement (AndroidEnrollPanel) à la place de la
// commande. La prop `android` (« Ajouter un téléphone Android ») ouvre la fenêtre déjà sur Android.
import { useMachineGroups } from '~/composables/useMachineGroups'
import { apiErrorKey } from '~/utils/api-errors'
import { INSTALL_TARGETS, type InstallInfo } from '~/utils/install-command'
import { formatDateTime } from '~/utils/parc-format'

const open = defineModel<boolean>('open', { default: false })
const props = defineProps<{ defaultGroup?: string; android?: boolean }>()
const emit = defineEmits<{ created: [] }>()

const { t, locale } = useI18n()
const api = useRmmClient()
const { groups } = useMachineGroups()

/** Entrée Android de la liste des systèmes, à côté des cibles de l'agent (INSTALL_TARGETS). */
const ANDROID = 'android'
const SYSTEMS = [...INSTALL_TARGETS.map((x) => x.key), ANDROID]

/** Durées proposées (au plus 30 jours côté serveur). */
const VALIDITY = [
  { key: 'hour', seconds: 3600 },
  { key: 'day', seconds: 86400 },
  { key: 'week', seconds: 7 * 86400 },
  { key: 'month', seconds: 30 * 86400 },
] as const

const label = ref('')
const groupId = ref('')
const validity = ref<number>(86400)
const maxUses = ref<number>(1)
const pending = ref(false)
const error = ref<string | null>(null)
const system = ref<string>(INSTALL_TARGETS[0]!.key)
const isAndroid = computed(() => system.value === ANDROID)

// Résultat de la création : vit seulement le temps de la boîte.
const secret = ref<string | null>(null)
const install = ref<InstallInfo | null>(null)
const expiresAt = ref<string | null>(null)
const copied = ref(false)

function reset() {
  label.value = ''
  groupId.value = props.defaultGroup || groups.value[0]?.id || ''
  validity.value = 86400
  maxUses.value = 1
  error.value = null
  system.value = props.android ? ANDROID : INSTALL_TARGETS[0]!.key
  secret.value = null
  install.value = null
  expiresAt.value = null
  copied.value = false
}

watch(open, (v) => {
  // À l'ouverture : formulaire vierge. À la fermeture : le secret est oublié.
  reset()
  if (!v) secret.value = null
}, { immediate: true })

const usesValid = computed(() => Number.isInteger(maxUses.value) && maxUses.value >= 1 && maxUses.value <= 10000)
const valid = computed(() => label.value.trim().length > 0 && !!groupId.value && usesValid.value)

async function create() {
  if (!valid.value || pending.value) return
  pending.value = true
  error.value = null
  try {
    const { data, error: err } = await api.POST('/enrollment-tokens', {
      body: { label: label.value.trim(), group_id: groupId.value, valid_for_secs: validity.value, max_uses: maxUses.value },
    })
    if (err || !data) {
      error.value = t(apiErrorKey(err))
      return
    }
    secret.value = data.secret
    expiresAt.value = data.token.expires_at
    install.value = data.install
    emit('created')
  } catch (e) {
    error.value = t(apiErrorKey(e))
  } finally {
    pending.value = false
  }
}

async function copySecret() {
  if (!secret.value) return
  try {
    await navigator.clipboard.writeText(secret.value)
    copied.value = true
  } catch {
    copied.value = false
  }
}
</script>

<template>
  <RmmModal
    v-model:open="open"
    :icon="isAndroid ? 'mobile-2' : 'add-to-queue'"
    width="580px"
    :title="isAndroid ? $t('enrollment.android.title') : $t('enrollment.create.title')"
    :description="secret ? (isAndroid ? $t('enrollment.android.doneDescription') : $t('enrollment.create.doneDescription')) : (isAndroid ? $t('enrollment.android.description') : $t('enrollment.create.description'))"
    :primary-label="secret ? $t('enrollment.create.close') : $t('enrollment.create.submit')"
    :primary-disabled="!secret && (!valid || pending)"
    :hide-cancel="!!secret"
    :foot-note="secret ? $t('enrollment.create.expires', { date: formatDateTime(expiresAt, locale) }) : undefined"
    @primary="secret ? (open = false) : create()"
  >
    <template v-if="!secret">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('enrollment.fields.label') }}</span>
        <input v-model="label" class="rmm-input" maxlength="120" :placeholder="$t('enrollment.fields.labelPlaceholder')" data-test="token-label">
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('enrollment.fields.group') }}</span>
        <select v-model="groupId" class="rmm-input cursor-pointer" data-test="token-group">
          <option value="" disabled>{{ $t('enrollment.fields.chooseGroup') }}</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
        <span v-if="groups.length === 0" class="text-xs text-(--warn)">{{ $t('enrollment.fields.noGroup') }}</span>
      </label>
      <div class="grid grid-cols-2 gap-4">
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('enrollment.fields.validity') }}</span>
          <select v-model.number="validity" class="rmm-input cursor-pointer" data-test="token-validity">
            <option v-for="v in VALIDITY" :key="v.key" :value="v.seconds">{{ $t(`enrollment.validity.${v.key}`) }}</option>
          </select>
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('enrollment.fields.maxUses') }}</span>
          <input v-model.number="maxUses" type="number" min="1" max="10000" step="1" class="rmm-input font-mono" data-test="token-uses">
          <span class="text-xs" :class="usesValid ? 'text-(--text-3)' : 'text-(--err)'">{{ $t('enrollment.fields.maxUsesHint') }}</span>
        </label>
      </div>
      <FormError :message="error" />
    </template>

    <template v-else>
      <div role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-[13px]" data-test="secret-once">
        <RmmIcon name="warning" :size="18" class="text-(--warn)" />
        <span>{{ $t('enrollment.create.secretOnce') }}</span>
      </div>
      <div class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('enrollment.create.secret') }}</span>
        <div class="flex gap-2">
          <code class="flex-1 min-w-0 px-3 py-2.5 rounded-(--radius-sm) bg-(--surface-2) font-mono text-[13px] break-all select-all" data-test="secret">{{ secret }}</code>
          <button type="button" class="rmm-btn" data-test="copy-secret" @click="copySecret"><RmmIcon :name="copied ? 'check' : 'content-copy'" :size="18" />{{ copied ? $t('parc.copied') : $t('parc.copy') }}</button>
        </div>
      </div>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('enrollment.install.system') }}</span>
        <select v-model="system" class="rmm-input cursor-pointer" data-test="install-target">
          <option v-for="key in SYSTEMS" :key="key" :value="key">{{ $t(`enrollment.install.targets.${key}`) }}</option>
        </select>
      </label>
      <AndroidEnrollPanel v-if="isAndroid" :install="install ?? {}" :secret="secret" />
      <AgentInstallPanel v-else :install="install ?? {}" :target-key="system" />
    </template>
  </RmmModal>
</template>
