// Écran « Ajouter une structure » (issue #253) : quatre étapes, état désactivé, refus, erreurs traduites.
// Textes attendus en clair (fr.json importé ici est compilé par le module i18n). Le serveur est simulé par `registerEndpoint` ; la session et le changement d'organisation par `useConsole`.
import { mockNuxtImport, registerEndpoint } from '@nuxt/test-utils/runtime'
import { createError, getMethod, readBody } from 'h3'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import OnboardingPage from '~/pages/onboarding.vue'

import { mount, resetApp, settle, waitFor } from './helpers'

const COMPANY = { siren: '552032534', siret: null, name: 'DANONE', legalCategory: '5599', activityCode: '70.10Z', address: '17 BOULEVARD HAUSSMANN', postalCode: '75009', city: 'PARIS', partialDiffusion: false }
const ID = 'onb_0123456789abcdef01234567'
const DECLARED = { ...COMPANY, siren: '', name: 'Acme Inc', activityCode: null, country: 'US', idKind: 'registration', companyId: 'DE-7654321', source: 'declared', autoCheck: 'none' }

type Status = 'draft' | 'signing' | 'completed' | 'declined'
function onboarding(status: Status, extra: Record<string, unknown> = {}) {
  return { id: ID, status, company: COMPANY, usage: null, signer: null, templateVersion: null, contractSha256: null, signedSha256: null, organizationId: null, signingUrl: null, ...extra }
}

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    user: ref<{ name: string; email: string } | null>({ name: 'Anne Durand', email: 'anne@example.test' }),
    switched: [] as string[],
    navigations: [] as unknown[],
    posts: [] as { path: string; body: unknown }[],
    list: { enabled: true, onboardings: [] } as { enabled: boolean; onboardings: unknown[]; reason?: string; foreign?: { vies: boolean; companiesHouse: boolean; contract: boolean } },
    lookupError: null as string | null,
  }
})

mockNuxtImport('useConsole', () => () => ({ user: h.user, switchOrganization: async (id: string) => void h.switched.push(id) }))
mockNuxtImport('navigateTo', () => (to: unknown) => {
  h.navigations.push(to)
  return Promise.resolve()
})
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

async function record(event: Parameters<typeof readBody>[0], path: string) {
  const body = await readBody(event)
  h.posts.push({ path, body })
  return body as Record<string, unknown>
}

registerEndpoint('/api/console/onboarding', async (event) => {
  if (getMethod(event) === 'POST') {
    const body = await record(event, 'start')
    // Hors de France (issue #263) : déclaration, à vérifier.
    if (body.country) return onboarding('draft', { country: body.country, verification: 'pending_review', reviewNote: null, company: DECLARED })
    return onboarding('draft')
  }
  return h.list
})
registerEndpoint('/api/console/onboarding/lookup', async (event) => {
  await record(event, 'lookup')
  if (h.lookupError) throw createError({ statusCode: 422, statusMessage: h.lookupError, data: { code: h.lookupError } })
  return COMPANY
})
registerEndpoint(`/api/console/onboarding/${ID}/usage`, async (event) => {
  const body = await record(event, 'usage')
  return onboarding('draft', { usage: body.usage })
})
registerEndpoint(`/api/console/onboarding/${ID}/contract`, async (event) => {
  const body = await record(event, 'contract')
  return onboarding('signing', { usage: 'msp', signer: body.signer, signingUrl: 'https://esign.example.test/sign/1' })
})
registerEndpoint(`/api/console/onboarding/${ID}/cancel`, async (event) => {
  await record(event, 'cancel')
  return onboarding('draft', { usage: 'msp' })
})
registerEndpoint(`/api/console/onboarding/${ID}`, () => onboarding('signing', { usage: 'msp', signingUrl: 'https://esign.example.test/sign/1' }))

beforeEach(async () => {
  h.switched.length = 0
  h.navigations.length = 0
  h.posts.length = 0
  h.list = { enabled: true, onboardings: [], reason: undefined, foreign: undefined }
  h.lookupError = null
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('écran Ajouter une structure', () => {
  it('instance sans prestataire de signature : écran désactivé', async () => {
    h.list = { enabled: false, onboardings: [], reason: 'disabled' }
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="onboarding-disabled"]').exists())
    // Drapeau éteint (défaut) : message clair, aucun formulaire, aucune requête d'écriture.
    expect(w.text()).toContain('La signature électronique du contrat n’est pas encore disponible')
    expect(w.find('[data-test="company-number"]').exists()).toBe(false)
    expect(h.posts).toEqual([])
  })

  it('drapeau actif mais clés absentes : message dédié, aucune requête d’écriture', async () => {
    h.list = { enabled: false, onboardings: [], reason: 'keys_missing' }
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="onboarding-disabled"]').exists())
    expect(w.text()).toContain('le service n’est pas encore configuré')
    expect(h.posts).toEqual([])
  })

  it('mauvais signataire : la demande est annulée après confirmation, le formulaire du contrat se rouvre', async () => {
    h.list = { enabled: true, onboardings: [onboarding('signing', { usage: 'msp', signer: { firstName: 'Anne', lastName: 'Durand', email: 'faux@example.test', title: null }, signingUrl: 'https://esign.example.test/sign/1' })] }
    const confirm = vi.fn(() => true)
    const previous = window.confirm
    window.confirm = confirm
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="contract-cancel"]').exists())
    await w.get('[data-test="contract-cancel"]').trigger('click')
    await waitFor(() => h.posts.some((p) => p.path === 'cancel'))
    await waitFor(() => w.find('[data-test="contract-send"]').exists())
    expect(String((confirm.mock.calls[0] as unknown[] | undefined)?.[0])).toContain('faux@example.test')
    window.confirm = previous
  })

  it('annulation refusée à la confirmation : aucune requête', async () => {
    h.list = { enabled: true, onboardings: [onboarding('signing', { usage: 'msp', signingUrl: 'https://esign.example.test/sign/1' })] }
    const confirm = vi.fn(() => false)
    const previous = window.confirm
    window.confirm = confirm
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="contract-cancel"]').exists())
    await w.get('[data-test="contract-cancel"]').trigger('click')
    await settle()
    expect(h.posts.some((p) => p.path === 'cancel')).toBe(false)
    window.confirm = previous
  })

  it('parcours : SIREN vérifié, usage MSP, contrat envoyé au signataire prérempli', async () => {
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="company-number"]').exists())

    // Clé de Luhn fausse : message sous le champ, vérification impossible.
    await w.get('[data-test="company-number"]').setValue('552032535')
    expect(w.text()).toContain('Numéro invalide : vérifiez les chiffres saisis (clé de contrôle).')
    await w.get('[data-test="company-number"]').setValue('552 032 534')
    await w.get('form').trigger('submit')
    await waitFor(() => w.find('[data-test="company-preview"]').exists())
    expect(w.get('[data-test="company-preview"]').text()).toContain('DANONE')
    expect(h.posts[0]).toEqual({ path: 'lookup', body: { number: '552 032 534' } })

    await w.get('[data-test="company-confirm"]').trigger('click')
    await waitFor(() => w.find('[data-test="usage-msp"]').exists())
    await w.get('[data-test="usage-msp"] input').setValue(true)
    await w.get('[data-test="usage-save"]').trigger('click')
    await waitFor(() => w.find('[data-test="contract-send"]').exists())
    expect(h.posts.find((p) => p.path === 'usage')?.body).toEqual({ usage: 'msp' })

    // Signataire prérempli depuis le compte connecté.
    expect((w.get('[data-test="signer-first"]').element as HTMLInputElement).value).toBe('Anne')
    expect((w.get('[data-test="signer-last"]').element as HTMLInputElement).value).toBe('Durand')
    await w.get('[data-test="signer-title"]').setValue('Présidente')
    await w.get('[data-test="contract-send"]').trigger('click')
    await waitFor(() => w.find('[data-test="contract-status"]').exists())
    expect(h.posts.find((p) => p.path === 'contract')?.body).toMatchObject({ signer: { firstName: 'Anne', lastName: 'Durand', email: 'anne@example.test', title: 'Présidente' } })
    expect(w.get('[data-test="contract-sign"]').attributes('disabled')).toBeUndefined()
  })

  it('retour à l’étape Structure depuis le brouillon : autre SIREN possible', async () => {
    h.list = { enabled: true, onboardings: [onboarding('draft')] }
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="company-change"]').exists())
    await w.get('[data-test="company-change"]').trigger('click')
    await waitFor(() => w.find('[data-test="company-number"]').exists())
  })

  it('organisation activée : documents, puis ouverture de l’organisation', async () => {
    h.list = { enabled: true, onboardings: [onboarding('completed', { usage: 'internal', organizationId: 'org-1' })] }
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="onboarding-done"]').exists())
    expect(w.text()).toContain('L’organisation est prête : ajoutez vos premiers appareils.')
    await w.get('[data-test="open-organization"]').trigger('click')
    await waitFor(() => h.navigations.length > 0)
    expect(h.switched).toEqual(['org-1'])
    expect(h.navigations).toEqual(['/'])
  })

  it('signature refusée : message, et le parcours reprend à l’étape Structure', async () => {
    h.list = { enabled: true, onboardings: [onboarding('declined')] }
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="onboarding-ended"]').exists())
    expect(w.text()).toContain('La signature du contrat a été refusée. Vous pouvez recommencer.')
    expect(w.find('[data-test="company-number"]').exists()).toBe(true)
  })

  it('entreprise cessée : erreur du serveur traduite', async () => {
    h.lookupError = 'COMPANY_INACTIVE'
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="company-number"]').exists())
    await w.get('[data-test="company-number"]').setValue('552032534')
    await w.get('form').trigger('submit')
    await waitFor(() => w.text().includes('Cette entreprise est cessée ou cet établissement est fermé.'))
    await settle()
    expect(w.find('[data-test="company-preview"]').exists()).toBe(false)
  })
})

describe('écran Ajouter une structure : hors de France (issue #263)', () => {
  it('pays sans fournisseur : déclaration envoyée avec le pays, statut « à vérifier » affiché', async () => {
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="company-country"]').exists())
    await w.get('[data-test="company-country"]').setValue('US')
    await waitFor(() => w.find('[data-test="foreign-declare"]').exists())
    expect(w.find('[data-test="foreign-manual"]').exists()).toBe(true)
    await w.get('[data-test="company-number"]').setValue('de-7654321')
    await w.get('[data-test="declared-name"]').setValue('Acme Inc')
    await w.get('[data-test="declared-address"]').setValue('1 Market St')
    await w.get('[data-test="declared-city"]').setValue('Wilmington')
    await settle()
    expect(w.get('[data-test="declare-submit"]').attributes('disabled')).toBeUndefined()
    await w.get('[data-test="foreign-declare"]').trigger('submit')
    await waitFor(() => h.posts.some((p) => p.path === 'start'))
    expect(h.posts.find((p) => p.path === 'start')?.body).toMatchObject({ country: 'US', declared: { name: 'Acme Inc', number: 'de-7654321', address: '1 Market St', city: 'Wilmington' } })
    // Aucune vérification automatique demandée pour ce pays.
    expect(h.posts.some((p) => p.path === 'lookup')).toBe(false)
    await waitFor(() => w.find('[data-test="verification-status"]').exists())
    expect(w.get('[data-test="verification-status"]').text()).toContain('à vérifier par un administrateur')
  })

  it('UE avec VIES actif : vérification automatique avec le pays ; France inchangée sans pays', async () => {
    h.list = { enabled: true, onboardings: [], reason: undefined, foreign: { vies: true, companiesHouse: false, contract: false } }
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="company-number"]').exists())
    await w.get('[data-test="company-number"]').setValue('552 032 534')
    await w.get('form').trigger('submit')
    await waitFor(() => h.posts.some((p) => p.path === 'lookup'))
    expect(h.posts.find((p) => p.path === 'lookup')?.body).toEqual({ number: '552 032 534' })
    await w.get('[data-test="company-country"]').setValue('DE')
    await settle()
    expect(w.find('[data-test="foreign-declare"]').exists()).toBe(false)
    await w.get('[data-test="company-number"]').setValue('DE123456789')
    await w.get('form').trigger('submit')
    await waitFor(() => h.posts.filter((p) => p.path === 'lookup').length === 2)
    expect(h.posts.filter((p) => p.path === 'lookup')[1]?.body).toEqual({ country: 'DE', number: 'DE123456789' })
  })

  it('structure déclarée en attente : le contrat est bloqué, avec un message', async () => {
    h.list = { enabled: true, onboardings: [onboarding('draft', { usage: 'internal', country: 'US', verification: 'pending_review', reviewNote: null, company: DECLARED })] }
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="contract-blocked"]').exists())
    expect(w.find('[data-test="contract-send"]').exists()).toBe(false)
    expect(w.text()).toContain('Le contrat sera disponible dès que la structure aura été vérifiée')
  })

  it('structure refusée : motif affiché', async () => {
    h.list = { enabled: true, onboardings: [onboarding('draft', { usage: 'internal', country: 'US', verification: 'rejected', reviewNote: 'Extrait illisible', company: DECLARED })] }
    const w = await mount(OnboardingPage, { route: '/onboarding' })
    await waitFor(() => w.find('[data-test="verification-status"]').exists())
    expect(w.get('[data-test="verification-status"]').text()).toContain('Extrait illisible')
    expect(w.find('[data-test="contract-send"]').exists()).toBe(false)
  })
})
