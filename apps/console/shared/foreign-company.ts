// Entreprises hors de France (onboarding d'une structure, issue #263, ADR 0037) : pays, nature de
// l'identifiant et contrôle de forme. Partagé par l'écran (contrôle à la saisie) et le serveur (contrôle qui
// fait foi). Le contrôle de forme n'est qu'un premier filtre : seul le fournisseur (VIES, Companies House) ou
// l'administrateur vérifie l'entreprise.

/** Identifiant d'une entreprise hors de France : TVA intracommunautaire, numéro Companies House, numéro libre. */
export type ForeignIdKind = 'vat' | 'gb_company' | 'registration'

/** États membres de l'UE hors France (code ISO 3166-1 alpha-2), vérifiables par VIES. */
export const EU_COUNTRIES = ['AT', 'BE', 'BG', 'CY', 'CZ', 'DE', 'DK', 'EE', 'ES', 'FI', 'GR', 'HR', 'HU', 'IE', 'IT', 'LT', 'LU', 'LV', 'MT', 'NL', 'PL', 'PT', 'RO', 'SE', 'SI', 'SK'] as const

/** Pays ISO 3166-1 alpha-2 (249 codes) ; la saisie en retire les DROM (`FRENCH_DROM`, rattachés à la France). */
export const COUNTRY_CODES: readonly string[] = [
  'AD', 'AE', 'AF', 'AG', 'AI', 'AL', 'AM', 'AO', 'AQ', 'AR', 'AS', 'AT', 'AU', 'AW', 'AX', 'AZ', 'BA', 'BB', 'BD', 'BE',
  'BF', 'BG', 'BH', 'BI', 'BJ', 'BL', 'BM', 'BN', 'BO', 'BQ', 'BR', 'BS', 'BT', 'BV', 'BW', 'BY', 'BZ', 'CA', 'CC', 'CD',
  'CF', 'CG', 'CH', 'CI', 'CK', 'CL', 'CM', 'CN', 'CO', 'CR', 'CU', 'CV', 'CW', 'CX', 'CY', 'CZ', 'DE', 'DJ', 'DK', 'DM',
  'DO', 'DZ', 'EC', 'EE', 'EG', 'EH', 'ER', 'ES', 'ET', 'FI', 'FJ', 'FK', 'FM', 'FO', 'FR', 'GA', 'GB', 'GD', 'GE', 'GF',
  'GG', 'GH', 'GI', 'GL', 'GM', 'GN', 'GP', 'GQ', 'GR', 'GS', 'GT', 'GU', 'GW', 'GY', 'HK', 'HM', 'HN', 'HR', 'HT', 'HU',
  'ID', 'IE', 'IL', 'IM', 'IN', 'IO', 'IQ', 'IR', 'IS', 'IT', 'JE', 'JM', 'JO', 'JP', 'KE', 'KG', 'KH', 'KI', 'KM', 'KN',
  'KP', 'KR', 'KW', 'KY', 'KZ', 'LA', 'LB', 'LC', 'LI', 'LK', 'LR', 'LS', 'LT', 'LU', 'LV', 'LY', 'MA', 'MC', 'MD', 'ME',
  'MF', 'MG', 'MH', 'MK', 'ML', 'MM', 'MN', 'MO', 'MP', 'MQ', 'MR', 'MS', 'MT', 'MU', 'MV', 'MW', 'MX', 'MY', 'MZ', 'NA',
  'NC', 'NE', 'NF', 'NG', 'NI', 'NL', 'NO', 'NP', 'NR', 'NU', 'NZ', 'OM', 'PA', 'PE', 'PF', 'PG', 'PH', 'PK', 'PL', 'PM',
  'PN', 'PR', 'PS', 'PT', 'PW', 'PY', 'QA', 'RE', 'RO', 'RS', 'RU', 'RW', 'SA', 'SB', 'SC', 'SD', 'SE', 'SG', 'SH', 'SI',
  'SJ', 'SK', 'SL', 'SM', 'SN', 'SO', 'SR', 'SS', 'ST', 'SV', 'SX', 'SY', 'SZ', 'TC', 'TD', 'TF', 'TG', 'TH', 'TJ', 'TK',
  'TL', 'TM', 'TN', 'TO', 'TR', 'TT', 'TV', 'TW', 'TZ', 'UA', 'UG', 'UM', 'US', 'UY', 'UZ', 'VA', 'VC', 'VE', 'VG', 'VI',
  'VN', 'VU', 'WF', 'WS', 'YE', 'YT', 'ZA', 'ZM', 'ZW',
]

/**
 * Départements et régions d'outre-mer (Guadeloupe, Martinique, Guyane, La Réunion, Mayotte) : la France, au
 * sens du parcours SIREN/SIRET. Ils sont retirés de la liste des pays et rattachés à `FR` (`franceOrCountry`).
 * Les collectivités d'outre-mer (Saint-Pierre-et-Miquelon, Saint-Barthélemy, Saint-Martin, Nouvelle-Calédonie,
 * Polynésie, Wallis-et-Futuna) restent dans la liste : leur couverture par SIRENE n'est pas vérifiée, et une
 * structure qui a un SIREN choisit « France ».
 */
export const FRENCH_DROM = ['GP', 'MQ', 'GF', 'RE', 'YT'] as const

const COUNTRY_SET = new Set(COUNTRY_CODES.filter((c) => !(FRENCH_DROM as readonly string[]).includes(c)))

/** Code saisi rattaché à la France pour un DROM, inchangé sinon. */
export function franceOrCountry(code: string): string {
  return (FRENCH_DROM as readonly string[]).includes(code) ? 'FR' : code
}

/** Pays reconnu (ISO 3166-1 alpha-2, en majuscules). La France est un pays comme un autre ici. */
export function isCountryCode(value: unknown): value is string {
  return typeof value === 'string' && COUNTRY_SET.has(value)
}

export function isEuCountry(country: string): boolean {
  return (EU_COUNTRIES as readonly string[]).includes(country)
}

/** Code pays de VIES : `EL` pour la Grèce, le code ISO ailleurs. */
export function viesCountryCode(country: string): string {
  return country === 'GR' ? 'EL' : country
}

export function foreignIdKind(country: string): ForeignIdKind {
  if (isEuCountry(country)) return 'vat'
  if (country === 'GB') return 'gb_company'
  return 'registration'
}

/**
 * Identifiant normalisé (majuscules, sans séparateurs ni préfixe pays de la TVA), ou `null` s'il n'a pas la
 * forme attendue pour ce pays.
 */
export function normalizeForeignId(country: string, input: unknown): string | null {
  if (typeof input !== 'string' || input.length > 60) return null
  const kind = foreignIdKind(country)
  if (kind === 'registration') return normalizeRegistrationId(input)
  let value = input.replace(/[\s.\u00a0\u202f-]/g, '').toUpperCase()
  if (kind === 'vat') {
    const prefix = viesCountryCode(country)
    if (value.startsWith(prefix)) value = value.slice(prefix.length)
    // Forme commune aux 26 États : 2 à 13 caractères, chiffres surtout (lettres et `+`/`*` en Irlande, à Chypre, aux Pays-Bas…).
    return /^[0-9A-Z+*]{2,13}$/.test(value) && /\d/.test(value) ? value : null
  }
  // Companies House : 8 caractères, chiffres complétés à gauche (« 6 » → « 00000006 ») ou préfixe de deux
  // lettres (SC, NI, OC…). Forme NON VÉRIFIÉE dans la documentation lue (exemple « 00000006 » seulement) : elle
  // ne sert qu'à la vérification automatique ; la déclaration accepte toute autre forme (`normalizeDeclaredId`).
  if (/^\d{1,8}$/.test(value)) return value.padStart(8, '0')
  return /^[A-Z]{2}\d{6}$/.test(value) ? value : null
}

/** Numéro d'immatriculation libre (lettres, chiffres, espaces, `/ . -`), quel que soit le pays. */
export function normalizeRegistrationId(input: unknown): string | null {
  if (typeof input !== 'string' || input.length > 60) return null
  const value = input.trim().replace(/\s+/g, ' ').toUpperCase()
  return /^[0-9A-Z][0-9A-Z ./-]{1,39}$/.test(value) ? value : null
}

/**
 * Identifiant DÉCLARÉ : la forme du pays (TVA, Companies House) si elle correspond, sinon un numéro
 * d'immatriculation libre. Le repli manuel n'a ainsi aucune impasse (entreprise sans numéro de TVA, numéro
 * britannique d'une forme non prévue) ; un numéro d'une autre nature n'est simplement pas vérifiable par le
 * fournisseur du pays.
 */
export function normalizeDeclaredId(country: string, input: unknown): { kind: ForeignIdKind; value: string } | null {
  const strict = normalizeForeignId(country, input)
  if (strict) return { kind: foreignIdKind(country), value: strict }
  const loose = normalizeRegistrationId(input)
  return loose ? { kind: 'registration', value: loose } : null
}

/** Identifiant tel qu'affiché (TVA avec son préfixe pays). */
export function displayForeignId(country: string, kind: ForeignIdKind, value: string): string {
  return kind === 'vat' ? `${viesCountryCode(country)}${value}` : value
}
