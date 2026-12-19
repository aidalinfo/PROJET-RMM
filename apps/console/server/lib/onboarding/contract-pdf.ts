// PDF du contrat d'abonnement d'une structure (issue #253), produit avec pdf-lib (MIT).
//
// MODÈLE PROVISOIRE, marqué « BROUILLON » sur chaque page : le texte définitif sera fourni par la relecture
// juridique (Maître Moussa). Il sera remplacé ici, avec une nouvelle `CONTRACT_TEMPLATE_VERSION` : la
// version est enregistrée avec chaque onboarding, et l'empreinte SHA-256 du PDF envoyé à la signature
// aussi.
//
// Polices standard du PDF (Helvetica, encodage WinAnsi) : aucun fichier de police embarqué. Un caractère
// hors WinAnsi (espace fine insécable, emoji…) est remplacé avant l'écriture, sans quoi pdf-lib lèverait.
//
// Champ de signature : posé par Openapi aux coordonnées données (coin haut gauche, en points, origine en
// haut à gauche de la page, cadre de 164 × 45 pt). Le gabarit réserve cette zone sous le bloc « Signature »
// de la dernière page et rend sa position (`placement`), passée telle quelle à la demande de signature.

import { degrees, PDFDocument, rgb, StandardFonts, type PDFFont, type PDFPage } from 'pdf-lib'

import { PRODUCT_NAME } from '../../../shared/brand'
import { displayForeignId, type ForeignIdKind } from '../../../shared/foreign-company'
import type { SignaturePlacement } from './esign'

export const CONTRACT_TEMPLATE_VERSION = '2026-12-18-brouillon-1'

export type StructureUsage = 'internal' | 'msp'

export interface ContractData {
  locale: 'fr' | 'en'
  /** URL publique de la console (`BETTER_AUTH_URL`) : le service souscrit. */
  serviceUrl: string
  company: {
    name: string
    siren: string
    siret: string | null
    address: string | null
    postalCode: string | null
    city: string | null
    activityCode: string | null
    /** Hors de France (ADR 0037) : pays et identifiant à la place du SIREN. */
    country?: string
    idKind?: ForeignIdKind
    companyId?: string
  }
  usage: StructureUsage
  signer: { firstName: string; lastName: string; email: string; title: string | null }
  onboardingId: string
  date: Date
}

export interface ContractPdf {
  pdf: Uint8Array
  placement: SignaturePlacement
  pageCount: number
}

const PAGE = { width: 595.28, height: 841.89 } // A4 en points
const MARGIN = 56
const BODY_SIZE = 10.5
const LEADING = 14.5
/** Cadre de signature d'Openapi (recette sandbox du 2026-10-23) et zone réservée autour. */
export const SIGNATURE_BOX = { width: 164, height: 45 }
const SIGNATURE_RESERVE = 150

interface Texts {
  title: string
  draft: string
  draftNotice: string
  between: string
  operator: (url: string) => string
  customer: string
  siren: string
  siret: string
  foreignId: Record<ForeignIdKind, string>
  country: string
  address: string
  naf: string
  representative: string
  usageTitle: string
  usage: Record<StructureUsage, string>
  clauses: [string, string][]
  signatureTitle: string
  signedBy: (name: string, email: string) => string
  reference: (id: string, version: string) => string
  date: (d: Date) => string
}

const FR: Texts = {
  title: `Contrat d'abonnement au service ${PRODUCT_NAME}`,
  draft: 'BROUILLON',
  draftNotice: 'Modèle provisoire, non contractuel : le texte définitif sera fourni par la relecture juridique.',
  between: 'Entre les soussignés',
  operator: (url) => `L'opérateur du service ${PRODUCT_NAME} accessible à l'adresse ${url}, ci-après « le Prestataire »,`,
  customer: 'et la structure suivante, ci-après « le Client » :',
  siren: 'SIREN',
  siret: 'SIRET',
  foreignId: { vat: 'Numéro de TVA intracommunautaire', gb_company: 'Numéro Companies House', registration: "Numéro d'immatriculation" },
  country: 'Pays',
  address: 'Adresse',
  naf: 'Code NAF',
  representative: 'Représentée par',
  usageTitle: 'Usage déclaré',
  usage: {
    internal: "Le Client utilise le service pour administrer son propre parc informatique.",
    msp: "Le Client utilise le service pour administrer le parc informatique d'un ou plusieurs de ses clients (prestataire de services infogérés).",
  },
  clauses: [
    ['Article 1 — Objet', "Le présent contrat définit les conditions dans lesquelles le Prestataire met à disposition du Client le service d'administration et de prise en main à distance du parc informatique."],
    ['Article 2 — Documents contractuels', "Les conditions générales d'utilisation et de vente en vigueur à la date de signature, ainsi que l'annexe relative à la protection des données personnelles, font partie du présent contrat."],
    ['Article 3 — Activation', "L'organisation du Client est activée sur le service après la signature électronique du présent contrat par son représentant."],
    ['Article 4 — Données personnelles', "Le Prestataire agit en qualité de sous-traitant au sens du règlement (UE) 2016/679 pour les données du parc administré par le Client."],
    ['Article 5 — Durée et résiliation', "Le contrat prend effet à la date de signature, pour une durée indéterminée. Les conditions de résiliation et de conservation des données sont celles des conditions générales."],
  ],
  signatureTitle: 'Signature du représentant du Client',
  signedBy: (name, email) => `${name} (${email}), signature électronique avec code à usage unique.`,
  reference: (id, version) => `Référence ${id} — modèle ${version}`,
  date: (d) => `Établi le ${d.toLocaleDateString('fr-FR', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' })}`,
}

const EN: Texts = {
  title: `${PRODUCT_NAME} service subscription agreement`,
  draft: 'DRAFT',
  draftNotice: 'Provisional template, not binding: the final text will be provided by the legal review.',
  between: 'Between the undersigned',
  operator: (url) => `The operator of the ${PRODUCT_NAME} service available at ${url}, hereinafter "the Provider",`,
  customer: 'and the following organisation, hereinafter "the Customer":',
  siren: 'SIREN',
  siret: 'SIRET',
  foreignId: { vat: 'VAT number', gb_company: 'Companies House number', registration: 'Registration number' },
  country: 'Country',
  address: 'Address',
  naf: 'NAF code',
  representative: 'Represented by',
  usageTitle: 'Declared use',
  usage: {
    internal: 'The Customer uses the service to manage its own IT fleet.',
    msp: 'The Customer uses the service to manage the IT fleet of one or more of its clients (managed service provider).',
  },
  clauses: [
    ['Article 1 — Purpose', 'This agreement sets out the terms under which the Provider makes the remote fleet management and remote control service available to the Customer.'],
    ['Article 2 — Contract documents', 'The terms of use and sale in force on the date of signature, and the personal data protection appendix, form part of this agreement.'],
    ['Article 3 — Activation', "The Customer's organisation is activated on the service once its representative has electronically signed this agreement."],
    ['Article 4 — Personal data', 'The Provider acts as a processor within the meaning of Regulation (EU) 2016/679 for the data of the fleet managed by the Customer.'],
    ['Article 5 — Term and termination', 'The agreement takes effect on the date of signature, for an indefinite term. Termination and data retention follow the general terms.'],
  ],
  signatureTitle: "Signature of the Customer's representative",
  signedBy: (name, email) => `${name} (${email}), electronic signature with a one-time code.`,
  reference: (id, version) => `Reference ${id} — template ${version}`,
  date: (d) => `Issued on ${d.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' })}`,
}

/** Texte réduit à ce que la police standard sait écrire (WinAnsi). */
export function toWinAnsi(font: PDFFont, value: string): string {
  const supported = new Set(font.getCharacterSet())
  let out = ''
  for (const ch of value.normalize('NFC')) {
    const code = ch.codePointAt(0) ?? 0
    if (supported.has(code)) out += ch
    else if (ch === '\u202f' || ch === '\u2009' || ch === '\u2007') out += '\u00a0'
    else if (ch === '\n' || ch === '\t') out += ' '
    else out += '?'
  }
  return out
}

function wrap(font: PDFFont, size: number, value: string, width: number): string[] {
  const lines: string[] = []
  let line = ''
  for (const word of value.split(/ +/)) {
    const candidate = line ? `${line} ${word}` : word
    if (font.widthOfTextAtSize(candidate, size) <= width || !line) line = candidate
    else {
      lines.push(line)
      line = word
    }
  }
  if (line) lines.push(line)
  return lines
}

export async function renderContractPdf(data: ContractData): Promise<ContractPdf> {
  const t = data.locale === 'en' ? EN : FR
  const doc = await PDFDocument.create()
  doc.setTitle(toWinAnsiPlain(t.title))
  doc.setCreator(PRODUCT_NAME)
  doc.setProducer(PRODUCT_NAME)
  doc.setCreationDate(data.date)
  doc.setModificationDate(data.date)
  const regular = await doc.embedFont(StandardFonts.Helvetica)
  const bold = await doc.embedFont(StandardFonts.HelveticaBold)
  const width = PAGE.width - 2 * MARGIN

  let page: PDFPage = doc.addPage([PAGE.width, PAGE.height])
  let y = PAGE.height - MARGIN

  const newPage = () => {
    page = doc.addPage([PAGE.width, PAGE.height])
    y = PAGE.height - MARGIN
  }
  const ensure = (height: number) => {
    if (y - height < MARGIN) newPage()
  }
  const paragraph = (value: string, opts: { font?: PDFFont; size?: number; gap?: number } = {}) => {
    const font = opts.font ?? regular
    const size = opts.size ?? BODY_SIZE
    const lines = wrap(font, size, toWinAnsi(font, value), width)
    for (const line of lines) {
      ensure(LEADING)
      page.drawText(line, { x: MARGIN, y: y - size, size, font, color: rgb(0.1, 0.1, 0.12) })
      y -= size === BODY_SIZE ? LEADING : size + 6
    }
    y -= opts.gap ?? 6
  }

  paragraph(t.title, { font: bold, size: 16, gap: 4 })
  paragraph(t.draftNotice, { font: bold, size: 9, gap: 4 })
  paragraph(t.date(data.date), { size: 9, gap: 14 })
  paragraph(t.between, { font: bold })
  paragraph(t.operator(data.serviceUrl))
  paragraph(t.customer)
  const c = data.company
  const place = [c.address, [c.postalCode, c.city].filter(Boolean).join(' ')].filter(Boolean).join(', ')
  paragraph(c.name, { font: bold, gap: 2 })
  if (c.country && c.country !== 'FR' && c.idKind && c.companyId) {
    const countryName = new Intl.DisplayNames([data.locale], { type: 'region', fallback: 'code' }).of(c.country) ?? c.country
    paragraph(`${t.country} : ${countryName} — ${t.foreignId[c.idKind]} : ${displayForeignId(c.country, c.idKind, c.companyId)}`, { gap: 2 })
  } else {
    paragraph(`${t.siren} : ${c.siren}${c.siret ? ` — ${t.siret} : ${c.siret}` : ''}`, { gap: 2 })
  }
  if (place) paragraph(`${t.address} : ${place}`, { gap: 2 })
  // Code NAF : France seulement (hors de France, `activityCode` est un code d'une autre nomenclature).
  if (c.activityCode && (!c.country || c.country === 'FR')) paragraph(`${t.naf} : ${c.activityCode}`, { gap: 2 })
  const signerName = `${data.signer.firstName} ${data.signer.lastName}`
  paragraph(`${t.representative} : ${signerName}${data.signer.title ? `, ${data.signer.title}` : ''}`, { gap: 12 })
  paragraph(t.usageTitle, { font: bold })
  paragraph(t.usage[data.usage], { gap: 12 })
  for (const [heading, body] of t.clauses) {
    ensure(LEADING * 3)
    paragraph(heading, { font: bold, gap: 2 })
    paragraph(body, { gap: 10 })
  }

  // Bloc de signature : titre, mention, puis le cadre réservé au champ d'Openapi.
  ensure(SIGNATURE_RESERVE)
  paragraph(t.signatureTitle, { font: bold, gap: 2 })
  paragraph(t.signedBy(signerName, data.signer.email), { size: 9, gap: 8 })
  const boxTop = y
  page.drawRectangle({ x: MARGIN, y: boxTop - SIGNATURE_BOX.height, width: SIGNATURE_BOX.width, height: SIGNATURE_BOX.height, borderColor: rgb(0.7, 0.7, 0.75), borderWidth: 0.6 })
  const placement: SignaturePlacement = { page: doc.getPageCount(), x: MARGIN, y: Math.round(PAGE.height - boxTop) }

  const pages = doc.getPages()
  const reference = toWinAnsi(regular, t.reference(data.onboardingId, CONTRACT_TEMPLATE_VERSION))
  pages.forEach((p, i) => {
    // Filigrane diagonal, puis pied de page (référence et pagination).
    p.drawText(t.draft, { x: 120, y: 260, size: 96, font: bold, color: rgb(0.85, 0.2, 0.2), opacity: 0.14, rotate: degrees(40) })
    p.drawText(`${reference} — ${i + 1}/${pages.length}`, { x: MARGIN, y: MARGIN / 2, size: 8, font: regular, color: rgb(0.4, 0.4, 0.45) })
  })

  const pdf = await doc.save({ useObjectStreams: false })
  return { pdf, placement, pageCount: pages.length }
}

/** Métadonnées du document : mêmes remplacements, sans police sous la main. */
function toWinAnsiPlain(value: string): string {
  return value.replace(/[\u202f\u2009\u2007]/g, '\u00a0')
}
