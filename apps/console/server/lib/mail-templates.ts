// Textes des courriels, en français et en anglais ; la mise en page vient des gabarits Maizzle
// (apps/console/emails, compilés dans server/lib/email/compiled.generated.ts). La langue suit celle de
// la console (cookie `rmm_locale`), puis l'en-tête Accept-Language, puis le français.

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

interface ActionTexts {
  subject: string
  preheader: string
  eyebrow: string
  title: string
  intro: string
  action: string
}

interface Texts {
  reset: ActionTexts & { validity: string; ignore: string }
  verify: ActionTexts & { ignore: string }
  invite: Omit<ActionTexts, 'subject' | 'title' | 'intro'> & {
    subject: (org: string) => string
    title: (org: string) => string
    intro: (inviter: string) => string
    organization: string
    validity: string
  }
  roles: Record<string, string>
  greeting: (name: string) => string
  fallback: string
  footer: string
}

const TEXTS: Record<MailLocale, Texts> = {
  fr: {
    reset: {
      subject: 'Réinitialisation de votre mot de passe',
      preheader: 'Choisissez un nouveau mot de passe pour votre compte.',
      eyebrow: 'Sécurité du compte',
      title: 'Nouveau mot de passe',
      intro: 'Une réinitialisation du mot de passe de votre compte a été demandée.',
      action: 'Choisir un nouveau mot de passe',
      validity: 'Ce lien est valable 30 minutes.',
      ignore: "Si vous n'êtes pas à l'origine de cette demande, ignorez ce message : votre mot de passe reste inchangé.",
    },
    verify: {
      subject: 'Confirmez votre adresse e-mail',
      preheader: 'Un clic pour activer votre compte.',
      eyebrow: 'Bienvenue',
      title: 'Confirmez votre adresse',
      intro: 'Confirmez votre adresse e-mail pour activer votre compte.',
      action: "Confirmer l'adresse",
      ignore: "Si vous n'avez pas demandé de compte, ignorez ce message.",
    },
    invite: {
      subject: (org) => `Invitation à rejoindre ${org}`,
      preheader: 'Une équipe vous attend dans la console.',
      eyebrow: 'Invitation',
      title: (org) => `Rejoignez ${org}`,
      intro: (inviter) => `${inviter} vous invite à rejoindre son organisation dans la console.`,
      organization: 'Organisation',
      action: "Accepter l'invitation",
      validity: 'Cette invitation est valable 7 jours.',
    },
    roles: { owner: 'Propriétaire', admin: 'Administrateur', technician: 'Technicien', viewer: 'Lecture seule' },
    greeting: (name) => `Bonjour ${name},`,
    fallback: 'Le bouton ne fonctionne pas ? Copiez ce lien dans votre navigateur :',
    footer: 'Message automatique envoyé par la console RMM.',
  },
  en: {
    reset: {
      subject: 'Reset your password',
      preheader: 'Choose a new password for your account.',
      eyebrow: 'Account security',
      title: 'New password',
      intro: 'A password reset was requested for your account.',
      action: 'Choose a new password',
      validity: 'This link is valid for 30 minutes.',
      ignore: 'If you did not request it, ignore this message: your password stays unchanged.',
    },
    verify: {
      subject: 'Confirm your email address',
      preheader: 'One click to activate your account.',
      eyebrow: 'Welcome',
      title: 'Confirm your address',
      intro: 'Confirm your email address to activate your account.',
      action: 'Confirm address',
      ignore: 'If you did not request an account, ignore this message.',
    },
    invite: {
      subject: (org) => `Invitation to join ${org}`,
      preheader: 'A team is waiting for you in the console.',
      eyebrow: 'Invitation',
      title: (org) => `Join ${org}`,
      intro: (inviter) => `${inviter} invites you to join their organisation in the console.`,
      organization: 'Organisation',
      action: 'Accept the invitation',
      validity: 'This invitation is valid for 7 days.',
    },
    roles: { owner: 'Owner', admin: 'Administrator', technician: 'Technician', viewer: 'Read-only' },
    greeting: (name) => `Hello ${name},`,
    fallback: 'Button not working? Paste this link into your browser:',
    footer: 'Automatic message sent by the RMM console.',
  },
}

/** Jetons communs à tous les courriels (pied de page, lien en clair). La console est l'origine du lien. */
function commonVars(locale: MailLocale, t: Texts, url: string): Record<string, string> {
  const origin = new URL(url).origin
  return { lang: locale, fallback: t.fallback, footer: t.footer, consoleUrl: origin, consoleHost: new URL(origin).host, actionUrl: url }
}

function text(lines: string[], action: { label: string; url: string }, after: string[]): string {
  return [...lines, '', `${action.label} : ${action.url}`, '', ...after].join('\n')
}

export function resetPasswordMail(locale: MailLocale, to: string, name: string, url: string): MailMessage {
  const t = TEXTS[locale]
  const r = t.reset
  return {
    to,
    subject: r.subject,
    text: text([t.greeting(name), r.intro], { label: r.action, url }, [r.validity, r.ignore]),
    html: fillEmail('reset-password', { ...commonVars(locale, t, url), ...r, greeting: t.greeting(name) }),
  }
}

export function verifyEmailMail(locale: MailLocale, to: string, name: string, url: string): MailMessage {
  const t = TEXTS[locale]
  const v = t.verify
  return {
    to,
    subject: v.subject,
    text: text([t.greeting(name), v.intro], { label: v.action, url }, [v.ignore]),
    html: fillEmail('verify-email', { ...commonVars(locale, t, url), ...v, greeting: t.greeting(name) }),
  }
}

export function invitationMail(locale: MailLocale, to: string, inviter: string, organization: string, role: string, url: string): MailMessage {
  const t = TEXTS[locale]
  const i = t.invite
  const roleLabel = t.roles[role] ?? role
  return {
    to,
    subject: i.subject(organization),
    text: text([i.intro(inviter), `${i.organization} : ${organization} (${roleLabel})`], { label: i.action, url }, [i.validity]),
    html: fillEmail('invitation', {
      ...commonVars(locale, t, url),
      preheader: i.preheader,
      eyebrow: i.eyebrow,
      title: i.title(organization),
      intro: i.intro(inviter),
      organizationLabel: i.organization,
      organization,
      role: roleLabel,
      action: i.action,
      validity: i.validity,
    }),
  }
}
