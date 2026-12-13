<script setup lang="ts">
// Menu « ⋯ » unique de la console (#125, arbitrage 5) : menu flottant au bureau, panneau qui s'ouvre
// depuis le bas sous 640 px (même seuil que les fiches, `list.css`). Les entrées sont des données
// (`items`) : un écran ne déplie jamais d'actions sur place derrière « ⋯ » ; le détail d'une ligne
// s'ouvre avec un chevron.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'

import type { MoreMenuItem } from '~/utils/more-menu'
import { usePhone } from '~/utils/phone'


const props = withDefaults(defineProps<{ items: MoreMenuItem[]; label?: string; triggerClass?: string; test?: string }>(), {
  label: undefined,
  triggerClass: 'rmm-icon-btn grid place-items-center rounded-(--radius-sm) border border-(--border) bg-(--surface) text-(--text-2) cursor-pointer hover:bg-(--surface-2)',
  test: 'more-actions',
})

const { t } = useI18n()
const phone = usePhone()
const open = ref(false)
const name = computed(() => props.label ?? t('common.moreActions'))

/** Entrées au format du menu flottant de Nuxt UI. */
const dropdownItems = computed(() =>
  props.items.map((i) => ({
    label: i.label,
    icon: i.icon,
    to: i.to,
    disabled: i.disabled,
    color: i.danger ? ('error' as const) : undefined,
    onSelect: i.onSelect,
  })),
)

function choose(item: MoreMenuItem) {
  if (item.disabled) return
  open.value = false
  item.onSelect?.()
}
</script>

<template>
  <UDrawer v-if="phone" v-model:open="open" direction="bottom" :title="name" :ui="{ content: 'bg-(--surface)' }">
    <button type="button" :class="triggerClass" :title="name" :aria-label="name" aria-haspopup="dialog" :aria-expanded="open" :data-test="test" data-menu="sheet">
      <RmmIcon name="more-horiz" :size="18" />
    </button>
    <template #body>
      <ul class="m-0 p-0 list-none flex flex-col pb-2" :data-test="`${test}-sheet`">
        <li v-for="item in items" :key="item.label">
          <NuxtLink
            v-if="item.to && !item.disabled"
            :to="item.to"
            class="w-full flex items-center gap-3 h-12 px-2 rounded-(--radius-sm) text-ui text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)"
            :data-test="item.test"
            @click="open = false"
          >
            <UIcon v-if="item.icon" :name="item.icon" class="size-5 shrink-0" />{{ item.label }}
          </NuxtLink>
          <button
            v-else
            type="button"
            class="w-full flex items-center gap-3 h-12 px-2 rounded-(--radius-sm) bg-transparent text-left text-ui cursor-pointer hover:bg-(--surface-2) disabled:opacity-50 disabled:cursor-default"
            :class="item.danger ? 'text-(--err)' : 'text-(--text)'"
            :disabled="item.disabled"
            :data-test="item.test"
            @click="choose(item)"
          >
            <UIcon v-if="item.icon" :name="item.icon" class="size-5 shrink-0" />{{ item.label }}
          </button>
        </li>
      </ul>
    </template>
  </UDrawer>
  <!-- Menu flottant de 640 à 959 px (tablette) : entrées de 44 px au doigt, comme les autres cibles. -->
  <UDropdownMenu v-else :items="dropdownItems" :content="{ align: 'end' }" :ui="{ item: 'max-[959.98px]:min-h-11' }">
    <button type="button" :class="triggerClass" :title="name" :aria-label="name" :data-test="test" data-menu="dropdown">
      <RmmIcon name="more-horiz" :size="18" />
    </button>
  </UDropdownMenu>
</template>
