// Enregistrement des sessions terminal (ADR 0024) : lecture du flux NDJSON (en-tête, événements, lignes
// illisibles), base64 → octets, durée, saisies regroupées par membre et rendues visibles.
import { describe, expect, it } from 'vitest'

import { base64ToBytes, formatClock, parseRecording, recordingDuration, typedLines, visibleInput } from '../../app/utils/terminal-recording'

const b64 = (text: string) => btoa(text)
const HEADER = { format: 'rmm-terminal-recording', version: 1, time_unit: 'ms', data_encoding: 'base64', width: 120, height: 30, opened_at: 1764583200, closed_at: null, shell: 'powershell', context: 'system', truncated: false }

function ndjson(...lines: unknown[]): string {
  return lines.map((l) => JSON.stringify(l)).join('\n') + '\n'
}

describe('enregistrement de terminal : lecture', () => {
  it('lit l’en-tête et chaque type d’événement', () => {
    const text = ndjson(
      HEADER,
      [0, 'o', b64('PS C:\\> ')],
      [120, 'i', b64('dir\r'), 'user-a'],
      [200, 'r', '132x50'],
      [300, 'm', 'output_limit'],
      [900, 'x', 0],
    )
    const { header, events, invalid } = parseRecording(text)
    expect(invalid).toBe(0)
    expect(header).toMatchObject({ width: 120, height: 30, opened_at: 1764583200, closed_at: null, truncated: false, shell: 'powershell' })
    expect(events.map((e) => e.kind)).toEqual(['o', 'i', 'r', 'm', 'x'])
    expect(new TextDecoder().decode((events[0] as { data: Uint8Array }).data)).toBe('PS C:\\> ')
    expect(events[1]).toMatchObject({ kind: 'i', user: 'user-a', t: 120 })
    expect(events[2]).toMatchObject({ kind: 'r', cols: 132, rows: 50 })
    expect(events[3]).toMatchObject({ kind: 'm', marker: 'output_limit' })
    expect(events[4]).toMatchObject({ kind: 'x', exitCode: 0 })
    expect(recordingDuration(events)).toBe(900)
  })

  it('ignore et compte les lignes illisibles, garde le reste', () => {
    const text = `${JSON.stringify(HEADER)}\npas du json\n${JSON.stringify([5, 'o', '%%%'])}\n${JSON.stringify([6, 'z', 'x'])}\n${JSON.stringify([7, 'o', b64('ok')])}\n`
    const { events, invalid } = parseRecording(text)
    expect(invalid).toBe(3)
    expect(events).toHaveLength(1)
  })

  it('sans en-tête : événements lus, en-tête absent', () => {
    expect(parseRecording(ndjson([1, 'o', b64('a')])).header).toBeNull()
    expect(recordingDuration([])).toBe(0)
  })

  it('base64 → octets exacts, y compris non UTF-8', () => {
    expect([...base64ToBytes('/wA=')]).toEqual([255, 0])
  })

  it('horloge m:ss et h:mm:ss', () => {
    expect(formatClock(0)).toBe('0:00')
    expect(formatClock(65_400)).toBe('1:05')
    expect(formatClock(3_725_000)).toBe('1:02:05')
  })
})

describe('enregistrement de terminal : saisies', () => {
  it('contrôles rendus visibles, retours arrière non appliqués', () => {
    expect(visibleInput('ls\x7f\x7fdir')).toBe('ls⌫⌫dir')
    expect(visibleInput('\x03')).toBe('^C')
    expect(visibleInput('\x1b[A\x1b[D\x1bOB')).toBe('↑←↓')
    expect(visibleInput('a\tb')).toBe('a⇥b')
    expect(visibleInput('\x1b[3~')).toBe('⎋')
  })

  it('une ligne par Entrée, par membre, dans l’ordre du temps', () => {
    const { events } = parseRecording(
      ndjson(
        HEADER,
        [10, 'i', b64('who'), 'user-a'],
        [20, 'i', b64('ami\r'), 'user-a'],
        [30, 'i', b64('exit'), 'user-b'],
        [40, 'i', b64('\r\n'), 'user-b'],
        [50, 'i', b64('\r'), 'user-a'],
        [60, 'i', b64('Motdepasse!\r'), 'user-a'],
        [70, 'i', b64('pending'), 'user-b'],
      ),
    )
    expect(typedLines(events)).toEqual([
      { user: 'user-a', t: 10, text: 'whoami' },
      { user: 'user-b', t: 30, text: 'exit' },
      { user: 'user-a', t: 60, text: 'Motdepasse!' },
      { user: 'user-b', t: 70, text: 'pending' },
    ])
  })

  it('UTF-8 coupé entre deux frappes : décodé en flux', () => {
    const bytes = new TextEncoder().encode('é\r')
    const part = (from: number, to: number) => btoa(String.fromCharCode(...bytes.slice(from, to)))
    const { events } = parseRecording(ndjson([1, 'i', part(0, 1), 'u'], [2, 'i', part(1, 3), 'u']))
    expect(typedLines(events)).toEqual([{ user: 'u', t: 2, text: 'é' }])
  })
})
