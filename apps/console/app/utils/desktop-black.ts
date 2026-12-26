// Image entièrement noire en prise en main (#409, #334), sans Vue : la visionneuse examine l'image
// décodée qu'elle vient de dessiner. Rien ne change dans le protocole, le relais ni l'agent.
//
// - L'écran est « présumé noir » à la première image d'une session ou d'un écran choisi. Seule une image
//   clé ouvre un épisode noir ; la première image visible clôt la présomption, et plus rien n'est lu
//   jusqu'au prochain changement d'écran (coût nul ensuite, pas de message pour un économiseur d'écran).
// - Pendant un épisode, toutes les images sont examinées, images delta et tuiles partielles comprises :
//   l'écran qui s'allume n'envoie pas forcément une nouvelle image clé.
// - Le message suit une minuterie, pas la cadence : sur un écran fixe l'agent n'envoie plus rien.

import type { VideoFrameHeader } from '~/utils/desktop-frames'

/** Composante RVB maximale encore tenue pour du noir : le décodage vidéo arrondit. */
export const BLACK_LEVEL = 8
/** Durée de noir continu avant le message. */
export const BLACK_DELAY_MS = 2000
/** Hauteur d'une bande lue : une image normale s'arrête à la première, sans copier le reste. */
export const BLACK_STRIP_ROWS = 64

/** Canevas de lecture, séparé du canevas affiché (le relire le ferait quitter le processeur graphique). */
export interface ProbeCanvas {
  width: number
  height: number
  getContext(kind: '2d', options?: { willReadFrequently?: boolean }): {
    drawImage(image: unknown, sx: number, sy: number, sw: number, sh: number, dx: number, dy: number, dw: number, dh: number): void
    getImageData(x: number, y: number, w: number, h: number): { data: ArrayLike<number> }
  } | null
}

export type ProbeFactory = () => ProbeCanvas

export const browserProbe: ProbeFactory = () => document.createElement('canvas') as unknown as ProbeCanvas

/**
 * L'image entière, à sa taille (une réduction effacerait les quelques pixels d'une invite de commandes),
 * est-elle noire ? `null` : illisible (pas de contexte 2D, lecture refusée), rien à en conclure.
 */
export function isBlackImage(image: { width: number; height: number }, createProbe: ProbeFactory = browserProbe): boolean | null {
  const { width, height } = image
  if (width === 0 || height === 0) return null
  try {
    const probe = createProbe()
    probe.width = width
    probe.height = Math.min(BLACK_STRIP_ROWS, height)
    const context = probe.getContext('2d', { willReadFrequently: true })
    if (!context) return null
    for (let top = 0; top < height; top += BLACK_STRIP_ROWS) {
      const rows = Math.min(BLACK_STRIP_ROWS, height - top)
      context.drawImage(image, 0, top, width, rows, 0, 0, width, rows)
      const { data } = context.getImageData(0, 0, width, rows)
      // Octets RVBA ; l'alpha ne compte pas.
      for (let i = 0; i < data.length; i += 4) {
        if ((data[i] as number) > BLACK_LEVEL || (data[i + 1] as number) > BLACK_LEVEL || (data[i + 2] as number) > BLACK_LEVEL) return false
      }
    }
    return true
  } catch {
    // Mémoire graphique refusée : pas de message plutôt qu'une session interrompue.
    return null
  }
}

/** Suit les images affichées et dit quand montrer, puis retirer, le message. */
export class BlackScreenWatch {
  private screen: number | null = null
  private presumed = true
  private timer: ReturnType<typeof setTimeout> | null = null
  private black = false

  constructor(private readonly onChange: (shown: boolean) => void) {}

  /** Image affichée ; `isBlack` n'est appelé que si la réponse peut changer quelque chose. */
  image(header: Pick<VideoFrameHeader, 'screen' | 'keyframe'>, isBlack: () => boolean | null): void {
    if (header.screen !== this.screen) {
      this.reset()
      this.screen = header.screen
    }
    if (!this.presumed || (!this.black && !header.keyframe)) return
    if (isBlack() !== true) {
      this.clear()
      this.presumed = false
      return
    }
    if (this.black) return
    this.black = true
    this.timer = setTimeout(() => {
      this.timer = null
      this.onChange(true)
    }, BLACK_DELAY_MS)
  }

  /** Nouvelle session, autre écran, fin ou sortie : message retiré, minuterie annulée. */
  reset(): void {
    this.clear()
    this.screen = null
    this.presumed = true
  }

  private clear(): void {
    if (this.timer) clearTimeout(this.timer)
    this.timer = null
    this.black = false
    this.onChange(false)
  }
}
