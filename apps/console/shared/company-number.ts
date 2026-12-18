// Numéros d'entreprise français (onboarding d'une structure, issue #253) : SIREN (9 chiffres) et SIRET
// (14 chiffres) se terminent par une clé de Luhn, qui attrape une faute de frappe avant tout appel au
// registre. Partagé par l'écran (contrôle à la saisie) et le serveur (contrôle qui fait foi).
//
// Exception de l'INSEE : les établissements de La Poste (SIREN 356000000) ne suivent pas Luhn ; la somme
// de leurs 14 chiffres est un multiple de 5.

export type CompanyNumberKind = 'siren' | 'siret'

const LA_POSTE_SIREN = '356000000'

/** Retire les séparateurs d'une saisie (espaces, points, tirets) et rien d'autre : une lettre reste et sera refusée. */
export function normalizeCompanyNumber(input: string): string {
  return input.replace(/[\s.\u00a0\u202f-]/g, '')
}

function luhn(digits: string): boolean {
  let sum = 0
  let double = false
  for (let i = digits.length - 1; i >= 0; i--) {
    let n = Number(digits[i])
    if (double) {
      n *= 2
      if (n > 9) n -= 9
    }
    sum += n
    double = !double
  }
  return sum % 10 === 0
}

export function isValidSiren(input: string): boolean {
  const digits = normalizeCompanyNumber(input)
  return /^\d{9}$/.test(digits) && luhn(digits)
}

export function isValidSiret(input: string): boolean {
  const digits = normalizeCompanyNumber(input)
  if (!/^\d{14}$/.test(digits) || !isValidSiren(digits.slice(0, 9))) return false
  if (digits.startsWith(LA_POSTE_SIREN)) return [...digits].reduce((s, c) => s + Number(c), 0) % 5 === 0
  return luhn(digits)
}

/** Nature d'un numéro saisi, ou `null` s'il n'est ni un SIREN ni un SIRET valides. */
export function parseCompanyNumber(input: string): { kind: CompanyNumberKind; value: string } | null {
  const value = normalizeCompanyNumber(input)
  if (isValidSiren(value)) return { kind: 'siren', value }
  if (isValidSiret(value)) return { kind: 'siret', value }
  return null
}
