// Avatars d'initiales (maquette) : initiales d'un nom et teinte stable par personne.

/**
 * Initiales d'un nom (avatars de la maquette) : première lettre ou premier chiffre des deux premiers mots,
 * ponctuation ignorée (« Aidalinfo (interne) » → « AI », pas « A( », #125). Sans lettre ni chiffre : « ? ».
 */
export function initials(name: string | null | undefined): string {
  const out = (name ?? '')
    .split(/\s+/)
    .map((w) => w.replace(/[^\p{L}\p{N}]/gu, ''))
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => (Array.from(w)[0] ?? '').toUpperCase())
    .join('')
  return out || '?'
}

/**
 * Teinte d'avatar stable dérivée du texte (oklch, comme la maquette). Seule la teinte est posée ici
 * (`--avatar-hue`) : la classe `rmm-avatar` (main.css) en tire le fond et le texte, avec une version
 * sombre sous `.dark` comme les avatars de la barre latérale (#125).
 */
export function avatarStyle(seed: string): Record<string, string> {
  let h = 0
  for (const ch of seed) h = (h * 31 + ch.charCodeAt(0)) % 360
  return { '--avatar-hue': String(h) }
}
