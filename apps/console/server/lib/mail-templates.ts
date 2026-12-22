// Courriels de la console, en français et en anglais ; la mise en page vient des gabarits Maizzle
// (apps/console/emails, compilés dans server/lib/email/compiled.generated.ts). La langue suit celle de
// la console (cookie `rmm_locale`), puis l'en-tête Accept-Language, puis le français.

import en from '../../i18n/locales/en.json'
import fr from '../../i18n/locales/fr.json'
import { brandMarkUrl } from './email/brand-mark'
import { fillEmail } from './email/templates'
import type { MailMessage } from './mailer'

export type MailLocale = 'fr' | 'en'

export const LOCALE_COOKIE = 'rmm_locale'

export function localeFromHeaders(headers: Headers | undefined | null): MailLocale {
  if (!headers) return 'fr'
  const cookie = headers.get('cookie') ?? ''
  const match = cookie.match(new RegExp(`(?:^|;\\s*)${LOCALE_COOKIE}=([a-z]{2})`))
  if (match?.[1] === 'en' || match?.[1] === 'fr') return match[1]
  const accept = headers.get('accept-language')?.toLowerCase() ?? ''
  const first = accept.split(',')[0]?.trim() ?? ''
  return first.startsWith('en') ? 'en' : 'fr'
}

// Les textes sont ceux de la console (i18n/locales/<langue>.json, bloc `emails`, et `roles`) : mêmes
// fichiers, mêmes paramètres `{x}`, sans charger vue-i18n côté serveur.

type Messages = typeof fr

const MESSAGES: Record<MailLocale, Messages> = { fr, en }

/** Paramètres `{x}` d'un message et littéraux vue-i18n `{'@'}`. */
function fmt(message: string, params: Record<string, string> = {}): string {
  return message.replace(/\{'([^']*)'\}|\{(\w+)\}/g, (_, literal: string | undefined, key: string | undefined) => literal ?? params[key ?? ''] ?? '')
}

/**
 * Jetons communs à tous les courriels (marque, pied de page, lien en clair). Le lien est construit sur
 * l'URL de base de l'installation (`BETTER_AUTH_URL`, auth.ts) : son origine sert aussi au signe.
 */
function commonVars(locale: MailLocale, url: string): Record<string, string> {
  const m = MESSAGES[locale]
  const origin = new URL(url).origin
  return {
    lang: locale,
    appName: m.app.name,
    brandMarkUrl: brandMarkUrl(origin),
    fallback: m.emails.fallback,
    footer: fmt(m.emails.footer, { app: m.app.name }),
    consoleUrl: origin,
    consoleHost: new URL(origin).host,
    actionUrl: url,
  }
}

function text(lines: string[], action: { label: string; url: string }, after: string[]): string {
  return [...lines, '', `${action.label} : ${action.url}`, '', ...after].join('\n')
}

export function resetPasswordMail(locale: MailLocale, to: string, name: string, url: string): MailMessage {
  const e = MESSAGES[locale].emails
  const r = e.reset
  const greeting = fmt(e.greeting, { name })
  return {
    to,
    subject: r.subject,
    text: text([greeting, r.intro], { label: r.action, url }, [r.validity, r.ignore]),
    html: fillEmail('reset-password', { ...commonVars(locale, url), ...r, greeting }),
  }
}

export function verifyEmailMail(locale: MailLocale, to: string, name: string, url: string): MailMessage {
  const e = MESSAGES[locale].emails
  const v = e.verify
  const greeting = fmt(e.greeting, { name })
  return {
    to,
    subject: v.subject,
    text: text([greeting, v.intro], { label: v.action, url }, [v.ignore]),
    html: fillEmail('verify-email', { ...commonVars(locale, url), ...v, greeting }),
  }
}

/** Inscription libre : lien pour choisir son mot de passe. Rien de saisi par la personne qui l'a demandé n'y figure. */
export function signupMail(locale: MailLocale, to: string, url: string): MailMessage {
  return addressMail(locale, to, url, MESSAGES[locale].emails.signup)
}

/** Inscription libre demandée pour une adresse qui a déjà un compte. `url` : la page de connexion. */
export function signupExistingMail(locale: MailLocale, to: string, url: string): MailMessage {
  return addressMail(locale, to, url, MESSAGES[locale].emails.signupExisting)
}

/** Courriel à une adresse dont le nom n'est pas connu, sur le gabarit de la vérification d'adresse. */
function addressMail(locale: MailLocale, to: string, url: string, m: Messages['emails']['signup']): MailMessage {
  const greeting = MESSAGES[locale].emails.hello
  return {
    to,
    subject: m.subject,
    text: text([greeting, m.intro], { label: m.action, url }, [m.ignore]),
    html: fillEmail('verify-email', { ...commonVars(locale, url), ...m, greeting }),
  }
}

export function invitationMail(locale: MailLocale, to: string, inviter: string, organization: string, role: string, url: string): MailMessage {
  const m = MESSAGES[locale]
  const i = m.emails.invite
  const roleLabel = (m.roles as Record<string, string>)[role] ?? role
  const intro = fmt(i.intro, { inviter })
  return {
    to,
    subject: fmt(i.subject, { organization }),
    text: text([intro, `${i.organization} : ${organization} (${roleLabel})`], { label: i.action, url }, [i.validity]),
    html: fillEmail('invitation', {
      ...commonVars(locale, url),
      preheader: i.preheader,
      eyebrow: i.eyebrow,
      title: fmt(i.title, { organization }),
      intro,
      organizationLabel: i.organization,
      organization,
      role: roleLabel,
      action: i.action,
      validity: i.validity,
    }),
  }
}

/** Action d'un administrateur de l'organisation sur le compte (issue #315, server/lib/member-admin.ts). */
export type AccountNoticeKind = 'disabled' | 'enabled' | 'twoFactorRequired' | 'twoFactorReset' | 'passwordChangeRequired'

/**
 * Prévient la personne visée d'une action d'administration sur son compte. `url` : la page de connexion,
 * construite sur l'URL de base de l'installation (`BETTER_AUTH_URL`), jamais en dur.
 */
export function accountNoticeMail(locale: MailLocale, kind: AccountNoticeKind, to: string, name: string, organization: string, actor: string, url: string): MailMessage {
  const e = MESSAGES[locale].emails
  const a = e.account
  const notice = a[kind]
  const greeting = fmt(e.greeting, { name })
  const by = fmt(a.by, { actor, organization })
  const intro = fmt(notice.intro, { by, organization })
  const unexpected = fmt(a.unexpected, { organization })
  return {
    to,
    subject: fmt(notice.subject, { organization }),
    text: text([greeting, intro, notice.next], { label: a.action, url }, [unexpected]),
    html: fillEmail('account-notice', {
      ...commonVars(locale, url),
      preheader: notice.preheader,
      eyebrow: notice.eyebrow,
      title: notice.title,
      greeting,
      intro,
      next: notice.next,
      action: a.action,
      unexpected,
    }),
  }
}
