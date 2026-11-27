// Gabarits des courriels, en français et en anglais. La langue suit celle de la console (cookie
// `rmm_locale`), puis l'en-tête Accept-Language, puis le français.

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

interface Texts {
  reset: { subject: string; intro: string; action: string; validity: string; ignore: string }
  verify: { subject: string; intro: string; action: string; ignore: string }
  invite: { subject: (org: string) => string; intro: (inviter: string, org: string, role: string) => string; action: string; validity: string }
  roles: Record<string, string>
  greeting: (name: string) => string
}

const TEXTS: Record<MailLocale, Texts> = {
  fr: {
    reset: {
      subject: 'Réinitialisation de votre mot de passe',
      intro: 'Une réinitialisation du mot de passe de votre compte a été demandée.',
      action: 'Choisir un nouveau mot de passe',
      validity: 'Ce lien est valable 30 minutes.',
      ignore: "Si vous n'êtes pas à l'origine de cette demande, ignorez ce message : votre mot de passe reste inchangé.",
    },
    verify: {
      subject: 'Confirmez votre adresse e-mail',
      intro: 'Confirmez votre adresse e-mail pour activer votre compte.',
      action: "Confirmer l'adresse",
      ignore: "Si vous n'avez pas demandé de compte, ignorez ce message.",
    },
    invite: {
      subject: (org) => `Invitation à rejoindre ${org}`,
      intro: (inviter, org, role) => `${inviter} vous invite à rejoindre l'organisation ${org} avec le rôle ${role}.`,
      action: "Accepter l'invitation",
      validity: 'Cette invitation est valable 7 jours.',
    },
    roles: { owner: 'Propriétaire', admin: 'Administrateur', technician: 'Technicien', viewer: 'Lecture seule' },
    greeting: (name) => `Bonjour ${name},`,
  },
  en: {
    reset: {
      subject: 'Reset your password',
      intro: 'A password reset was requested for your account.',
      action: 'Choose a new password',
      validity: 'This link is valid for 30 minutes.',
      ignore: 'If you did not request it, ignore this message: your password stays unchanged.',
    },
    verify: {
      subject: 'Confirm your email address',
      intro: 'Confirm your email address to activate your account.',
      action: 'Confirm address',
      ignore: 'If you did not request an account, ignore this message.',
    },
    invite: {
      subject: (org) => `Invitation to join ${org}`,
      intro: (inviter, org, role) => `${inviter} invites you to join the ${org} organisation as ${role}.`,
      action: 'Accept the invitation',
      validity: 'This invitation is valid for 7 days.',
    },
    roles: { owner: 'Owner', admin: 'Administrator', technician: 'Technician', viewer: 'Read-only' },
    greeting: (name) => `Hello ${name},`,
  },
}

function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c] ?? c)
}

function render(to: string, subject: string, lines: string[], action: { label: string; url: string }, after: string[]): MailMessage {
  const text = [...lines, '', `${action.label} : ${action.url}`, '', ...after].join('\n')
  const html = [
    '<div style="font-family:system-ui,sans-serif;font-size:14px;line-height:1.5;color:#1f2430">',
    ...lines.map((l) => `<p>${escapeHtml(l)}</p>`),
    `<p><a href="${escapeHtml(action.url)}" style="display:inline-block;padding:10px 16px;border-radius:8px;background:#2f5bd8;color:#fff;text-decoration:none">${escapeHtml(action.label)}</a></p>`,
    ...after.map((l) => `<p style="color:#5c6170">${escapeHtml(l)}</p>`),
    '</div>',
  ].join('')
  return { to, subject, text, html }
}

export function resetPasswordMail(locale: MailLocale, to: string, name: string, url: string): MailMessage {
  const t = TEXTS[locale]
  return render(to, t.reset.subject, [t.greeting(name), t.reset.intro], { label: t.reset.action, url }, [t.reset.validity, t.reset.ignore])
}

export function verifyEmailMail(locale: MailLocale, to: string, name: string, url: string): MailMessage {
  const t = TEXTS[locale]
  return render(to, t.verify.subject, [t.greeting(name), t.verify.intro], { label: t.verify.action, url }, [t.verify.ignore])
}

export function invitationMail(locale: MailLocale, to: string, inviter: string, organization: string, role: string, url: string): MailMessage {
  const t = TEXTS[locale]
  const roleLabel = t.roles[role] ?? role
  return render(to, t.invite.subject(organization), [t.invite.intro(inviter, organization, roleLabel)], { label: t.invite.action, url }, [t.invite.validity])
}
