// @vitest-environment happy-dom
// Image entièrement noire (#409) : lecture des pixels, puis message de la visionneuse (délai, retour de
// l'image, écran fixe, changement de moniteur, fermeture, vue seule). Le canevas de lecture est simulé :
// il rend les pixels de `screenPixels`, que le test change entre deux images.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'

import DesktopView from '../../app/components/DesktopView.vue'
import { BLACK_DELAY_MS, BLACK_LEVEL, BLACK_STRIP_ROWS, isBlackImage, type ProbeFactory } from '../../app/utils/desktop-black'
import { encodeVideoFrame, type VideoFrameHeader } from '../../app/utils/desktop-frames'
import type { DecoderInit } from '../../app/utils/desktop-session'
import { fakeApi, json, route } from './support/fake-api'
import { bytes, FakeSocket } from './support/fake-socket'
import { missingKeys, mountWith, settle } from './support/mount'

const WIDTH = 320
const HEIGHT = 200

/** Pixels non noirs de l'écran simulé : position et niveau (le reste vaut 0). */
let screenPixels: { x: number; y: number; level: number }[] = []
let reads: number[] = []

const probe: ProbeFactory = () => {
  let top = 0
  return {
    width: 0,
    height: 0,
    getContext: () => ({
      drawImage: (_image, _sx, sy) => {
        top = sy
      },
      getImageData: (_x, _y, w, h) => {
        reads.push(top)
        const data = new Uint8ClampedArray(w * h * 4)
        for (const p of screenPixels) {
          if (p.y >= top && p.y < top + h) data[((p.y - top) * w + p.x) * 4 + 1] = p.level
        }
        return { data }
      },
    }),
  }
}

beforeEach(() => {
  screenPixels = []
  reads = []
})

describe('isBlackImage', () => {
  const image = { width: WIDTH, height: HEIGHT }

  it('noir, et presque noir (arrondi du décodage vidéo)', () => {
    expect(isBlackImage(image, probe)).toBe(true)
    screenPixels = [{ x: 3, y: 3, level: BLACK_LEVEL }]
    expect(isBlackImage(image, probe)).toBe(true)
  })

  it('quelques pixels clairs, jusqu’au dernier de l’image, suffisent', () => {
    screenPixels = [{ x: WIDTH - 1, y: HEIGHT - 1, level: BLACK_LEVEL + 1 }]
    expect(isBlackImage(image, probe)).toBe(false)
  })

  it('une image noire est lue en entier ; une image normale s’arrête à la première bande', () => {
    isBlackImage(image, probe)
    expect(reads).toEqual([0, BLACK_STRIP_ROWS, BLACK_STRIP_ROWS * 2, BLACK_STRIP_ROWS * 3])
    reads = []
    screenPixels = [{ x: 0, y: 0, level: 200 }]
    isBlackImage(image, probe)
    expect(reads).toEqual([0])
  })

  it('sans contexte 2D ou si la lecture échoue : rien à conclure', () => {
    expect(isBlackImage(image, () => ({ width: 0, height: 0, getContext: () => null }))).toBeNull()
    expect(isBlackImage(image, () => {
      throw new Error('mémoire')
    })).toBeNull()
  })
})

const MACHINE_ID = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const SESSION = '5b1e7c1a-3f0e-4c8e-9a51-6f1d2b7c9e01'
const machine = { id: MACHINE_ID, agent_id: 'ab'.repeat(32), group_id: 'g1', hostname: 'SRV-CORE', agent_version: '0.17.25', status: 'online', enrolled_at: '2026-11-01T10:00:00Z', os_family: 'windows', disabled_at: null }

// Repli JPEG : image décodée sans `VideoDecoder`, une promesse par tuile.
const header = (extra: Partial<VideoFrameHeader> = {}): VideoFrameHeader => ({ codec: 'jpeg_tiles', keyframe: true, screen: 0, width: WIDTH, height: HEIGHT, timestampUs: 10, inputSeq: 0, ...extra })
/** Une tuile JPEG (contenu indifférent) : nombre, puis x, y, largeur, hauteur, longueur, octets. */
const oneTile = (() => {
  const body = new Uint8Array(2 + 12 + 1)
  const view = new DataView(body.buffer)
  view.setUint16(0, 1, true)
  view.setUint16(6, 16, true)
  view.setUint16(8, 16, true)
  view.setUint32(10, 1, true)
  return body
})()

async function openViewer(options: { locale?: 'fr' | 'en'; viewOnly?: boolean; os?: string } = {}) {
  const api = fakeApi([route('POST', `/machines/${MACHINE_ID}/desktop-sessions`, () => json({ session_id: SESSION, machine_id: MACHINE_ID, consent_mode: 'none', joined: false, view_only: options.viewOnly === true, viewer: { session_id: SESSION, token: 'jeton-de-jambe', expires_in_secs: 60, path: `/api/v1/desktop-sessions/${SESSION}/viewer`, subprotocol: 'rmm.relay.v1', relay_protocol_version: 1 } }, 201))])
  const w = mountWith(DesktopView, api, {
    machine: { ...machine, os_family: options.os ?? 'windows' },
    apiBase: 'https://console.exemple.fr/api/v1',
    getToken: async () => 'jwt-better-auth',
    createSocket: FakeSocket.create,
    createDecoder: null,
    createBitmap: async () => ({ close: () => {} }),
    createProbe: probe,
  }, options.locale ?? 'fr')
  await w.get('[data-test="open-desktop"]').trigger('click')
  await settle()
  const socket = FakeSocket.last()
  socket.open()
  await settle()
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const send = async (extra: Partial<VideoFrameHeader> = {}) => {
    socket.receive(encodeVideoFrame(header(extra), oneTile))
    // Chaîne de promesses du repli JPEG, sans les minuteries (simulées).
    for (let i = 0; i < 20; i++) await Promise.resolve()
    await nextTick()
  }
  const wait = async (ms: number) => {
    vi.advanceTimersByTime(ms)
    await nextTick()
  }
  const banner = () => w.find('[data-test="black-screen"]')
  return { w, socket, send, wait, banner }
}

describe('DesktopView : image entièrement noire', () => {
  beforeEach(() => {
    FakeSocket.reset()
    missingKeys.length = 0
  })
  afterEach(() => {
    vi.useRealTimers()
    document.body.innerHTML = ''
    expect(missingKeys).toEqual([])
  })

  it('une seule image noire puis plus rien : message au bout du délai, annoncé, commandes intactes', async () => {
    const { w, send, wait, banner } = await openViewer()
    await send()
    await wait(BLACK_DELAY_MS - 1)
    expect(banner().exists()).toBe(false)
    await wait(1)
    expect(banner().text()).toBe('L’appareil n’envoie qu’une image noire. Sur Windows Server Core sans carte graphique, ce cas est connu. Le clavier et la souris restent transmis.')
    expect(banner().element.parentElement?.getAttribute('role')).toBe('status')
    expect(w.find('[data-test="terminate"]').exists()).toBe(true)
    expect(w.find('[data-test="keyboard-toggle"]').exists()).toBe(true)
  })

  it('la première image partielle visible le retire, sans nouvelle image clé, et plus rien n’est lu ensuite', async () => {
    const { send, wait, banner } = await openViewer()
    await send()
    await wait(BLACK_DELAY_MS)
    screenPixels = [{ x: 5, y: 150, level: 200 }]
    await send({ keyframe: false, timestampUs: 11 })
    expect(banner().exists()).toBe(false)

    // Économiseur d'écran ensuite : noir de nouveau, sans message ni lecture.
    screenPixels = []
    reads = []
    await send({ timestampUs: 12 })
    await wait(BLACK_DELAY_MS * 2)
    expect(banner().exists()).toBe(false)
    expect(reads).toEqual([])
  })

  it('image visible avant la fin du délai (résolution, réveil) : jamais de message', async () => {
    const { send, wait, banner } = await openViewer()
    await send()
    await wait(BLACK_DELAY_MS - 500)
    screenPixels = [{ x: 0, y: 0, level: 200 }]
    await send({ keyframe: false, width: WIDTH, timestampUs: 11 })
    await wait(BLACK_DELAY_MS * 2)
    expect(banner().exists()).toBe(false)
  })

  it('changement de moniteur : message retiré, puis délai repris sur le nouvel écran', async () => {
    const { w, socket, send, wait, banner } = await openViewer()
    socket.receive(bytes(1, JSON.stringify({ type: 'screens', selected: 0, screens: [0, 1].map((index) => ({ index, name: `DISPLAY${index + 1}`, x: index * WIDTH, y: 0, width: WIDTH, height: HEIGHT, primary: index === 0 })) })))
    await nextTick()
    await send()
    await wait(BLACK_DELAY_MS)
    await w.get('[data-test="screen-select"]').setValue('1')
    expect(banner().exists()).toBe(false)
    await send({ screen: 1 })
    await wait(BLACK_DELAY_MS - 1)
    expect(banner().exists()).toBe(false)
    await wait(1)
    expect(banner().exists()).toBe(true)
  })

  it.each(['terminate', 'leave'])('« %s » pendant le délai : la minuterie est annulée', async (action) => {
    const { w, send, wait, banner } = await openViewer()
    await send()
    await w.get(`[data-test="${action}"]`).trigger('click')
    await wait(BLACK_DELAY_MS * 2)
    expect(banner().exists()).toBe(false)
    expect(vi.getTimerCount()).toBe(0)
  })

  it('connexion perdue : le message disparaît avec la session', async () => {
    const { socket, send, wait, banner } = await openViewer()
    await send()
    await wait(BLACK_DELAY_MS)
    socket.drop(1006)
    await nextTick()
    expect(banner().exists()).toBe(false)
  })

  it.each([
    ['message affiché', BLACK_DELAY_MS],
    ['délai en cours', BLACK_DELAY_MS - 500],
  ])('consentement redemandé (%s) : rien à l’acceptation, puis délai repris sur l’image clé de la reprise', async (_cas, before) => {
    const { socket, send, wait, banner } = await openViewer()
    const consent = async (state: 'asking' | 'granted') => {
      socket.receive(bytes(1, JSON.stringify({ type: 'consent', state })))
      await nextTick()
    }
    await send()
    await wait(before)
    await consent('asking')
    await wait(BLACK_DELAY_MS * 2)
    await consent('granted')
    expect(banner().exists()).toBe(false)

    await send({ timestampUs: 11 })
    await wait(BLACK_DELAY_MS - 1)
    expect(banner().exists()).toBe(false)
    await wait(1)
    expect(banner().exists()).toBe(true)
  })

  it('vue seule : ne dit pas que le clavier et la souris sont transmis', async () => {
    const { send, wait, banner } = await openViewer({ viewOnly: true, locale: 'en' })
    await send()
    await wait(BLACK_DELAY_MS)
    expect(banner().text()).toBe('The device is only sending a black image. On Windows Server Core without a graphics card, this is a known case.')
  })

  it('hors Windows : ni mention de Server Core ; utilisateur consulté : bandeau du consentement seul', async () => {
    const { socket, send, wait, banner } = await openViewer({ os: 'linux' })
    await send()
    await wait(BLACK_DELAY_MS)
    expect(banner().text()).toBe('L’appareil n’envoie qu’une image noire. Le clavier et la souris restent transmis.')
    socket.receive(bytes(1, JSON.stringify({ type: 'consent', state: 'asking' })))
    await nextTick()
    expect(banner().exists()).toBe(false)
  })
})
