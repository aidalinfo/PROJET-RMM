// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import DeviceStatusPill from '../../app/components/DeviceStatusPill.vue'
import { fakeApi } from './support/fake-api'
import { mountWith } from './support/mount'

describe('pastille de statut appareil', () => {
  it.each([
    ['online', false, 'check-circle', 'bg-(--ok-soft)', 'En ligne'],
    ['offline', false, 'cloud-off', 'bg-(--neutral-soft)', 'Hors ligne'],
    ['online', true, 'block', 'bg-(--warn-soft)', 'Désactivé'],
  ])('affiche une icône et un mot pour %s', (status, disabled, icon, tone, label) => {
    const wrapper = mountWith(DeviceStatusPill, fakeApi([]), { status, disabled })
    expect(wrapper.classes()).toContain(tone)
    expect(wrapper.text()).toContain(label)
    expect(wrapper.get('rmm-icon-stub').attributes()).toMatchObject({ name: icon, size: '14' })
    wrapper.unmount()
  })
})
