// Mise en forme des valeurs du parc selon la langue de la console (Intl : aucune unité en dur).

export function intlLocale(locale: string): string {
  return locale === 'en' ? 'en-GB' : 'fr-FR'
}

const BYTE_UNITS = ['byte', 'kilobyte', 'megabyte', 'gigabyte', 'terabyte', 'petabyte'] as const

/** Taille en octets, en unités binaires (1 Go = 1024³ octets, comme l'explorateur Windows). */
export function formatBytes(bytes: number, locale: string): string {
  let value = Math.max(0, bytes)
  let unit = 0
  while (value >= 1024 && unit < BYTE_UNITS.length - 1) {
    value /= 1024
    unit++
  }
  return new Intl.NumberFormat(intlLocale(locale), {
    style: 'unit',
    unit: BYTE_UNITS[unit],
    unitDisplay: 'short',
    maximumFractionDigits: value >= 100 || unit === 0 ? 0 : 1,
  }).format(value)
}

export function formatPercent(ratio: number, locale: string): string {
  return new Intl.NumberFormat(intlLocale(locale), { style: 'percent', maximumFractionDigits: 0 }).format(ratio)
}

export function formatDateTime(value: string | Date | null | undefined, locale: string): string {
  if (!value) return ''
  return new Intl.DateTimeFormat(intlLocale(locale), { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(value))
}

export function formatDate(value: string | Date | null | undefined, locale: string): string {
  if (!value) return ''
  return new Intl.DateTimeFormat(intlLocale(locale), { dateStyle: 'medium' }).format(new Date(value))
}

export function formatTime(value: string | Date, locale: string): string {
  return new Intl.DateTimeFormat(intlLocale(locale), { hour: '2-digit', minute: '2-digit' }).format(new Date(value))
}

/** « il y a 5 min », « hier »… à partir d'une date passée. */
export function formatRelative(value: string | Date | null | undefined, locale: string, now: Date = new Date()): string {
  if (!value) return ''
  const seconds = Math.round((new Date(value).getTime() - now.getTime()) / 1000)
  const rtf = new Intl.RelativeTimeFormat(intlLocale(locale), { numeric: 'auto' })
  const abs = Math.abs(seconds)
  if (abs < 60) return rtf.format(seconds, 'second')
  if (abs < 3600) return rtf.format(Math.round(seconds / 60), 'minute')
  if (abs < 86400) return rtf.format(Math.round(seconds / 3600), 'hour')
  if (abs < 86400 * 30) return rtf.format(Math.round(seconds / 86400), 'day')
  return formatDate(value, locale)
}
