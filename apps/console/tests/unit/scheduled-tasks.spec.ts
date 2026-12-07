// Tâches planifiées (issue #98) : contrôle de forme de la récurrence avant envoi, choix proposés.
import { describe, expect, it } from 'vitest'

import { CATCHUP_CHOICES, CRON_PRESETS, cronLooksValid } from '../../app/utils/scheduled-tasks'

describe('cronLooksValid', () => {
  it('accepte cinq champs cron', () => {
    for (const expression of ['0 3 * * *', '*/15 8-18 * * mon-fri', ' 0 4 1,15 jan * ']) {
      expect(cronLooksValid(expression)).toBe(true)
    }
  })

  it('refuse un nombre de champs ou des caractères inattendus', () => {
    for (const expression of ['', '0 3 * *', '0 3 * * * *', '0 3 * * ; rm', '@daily']) {
      expect(cronLooksValid(expression)).toBe(false)
    }
  })

  it('propose des récurrences valides et des délais dans les bornes du serveur', () => {
    expect(CRON_PRESETS.every((p) => cronLooksValid(p.cron))).toBe(true)
    expect(CATCHUP_CHOICES.every((m) => m >= 0 && m <= 7 * 24 * 60)).toBe(true)
  })
})
