// Feedback Hub facultatif (docs/exploitation/feedback.md) : sans configuration rien n'est chargé, une
// configuration partielle est signalée sans bloquer la console, une configuration complète donne les
// options du script autonome en identité déclarée.
import { describe, expect, it } from 'vitest'

import { feedbackSetup } from '../../app/utils/feedback'

const complete = {
  endpoint: 'https://feedback.example.test/',
  projectKey: 'pk_Factice000',
  scriptUrl: 'https://static.example.test/feedback/feedback.global.js',
}

describe('configuration du Feedback Hub', () => {
  it('sans aucune variable : désactivé, rien à charger', () => {
    expect(feedbackSetup(undefined, {})).toEqual({ status: 'disabled' })
    expect(feedbackSetup({ endpoint: '', projectKey: ' ', scriptUrl: '', activation: '' }, {})).toEqual({ status: 'disabled' })
    // L'activation seule ne suffit pas à activer quoi que ce soit.
    expect(feedbackSetup({ activation: 'always' }, {})).toEqual({ status: 'disabled' })
  })

  it('partielle : signalée avec les variables manquantes, jamais chargée', () => {
    const setup = feedbackSetup({ endpoint: complete.endpoint, projectKey: complete.projectKey }, {})
    expect(setup).toEqual({ status: 'invalid', reason: expect.stringContaining('scriptUrl') })
  })

  it('URL invalides ou activation inconnue : signalées', () => {
    expect(feedbackSetup({ ...complete, endpoint: 'feedback.example.test' }, {}).status).toBe('invalid')
    expect(feedbackSetup({ ...complete, scriptUrl: 'javascript:alert(1)' }, {}).status).toBe('invalid')
    expect(feedbackSetup({ ...complete, activation: 'toujours' }, {}).status).toBe('invalid')
  })

  it('complète : options du script autonome, identité déclarée, barre sur ?feedback=1 par défaut', () => {
    const setup = feedbackSetup(complete, { release: '0.8.0', locale: 'en' })
    expect(setup).toEqual({
      status: 'ready',
      scriptUrl: complete.scriptUrl,
      options: {
        endpoint: 'https://feedback.example.test',
        projectKey: 'pk_Factice000',
        app: { name: 'Console RMM', release: '0.8.0', source: 'static' },
        activation: 'query',
        locale: 'en',
      },
    })
    if (setup.status !== 'ready') return
    // Pas de jeton signé : le SDK reste en identité déclarée, sans replay.
    expect(setup.options).not.toHaveProperty('getToken')
  })

  it('activation always et langue par défaut', () => {
    const setup = feedbackSetup({ ...complete, activation: 'always' }, {})
    expect(setup.status === 'ready' && setup.options).toMatchObject({ activation: 'always', locale: 'fr', app: { name: 'Console RMM', source: 'static' } })
  })
})
