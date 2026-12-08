// Envoi des courriels de la console (réinitialisation, vérification, invitation).
//
// SMTP dès que `SMTP_HOST` et `SMTP_PORT` sont définis (les aperçus Sève capturent ce SMTP). Sinon :
// - en développement, le courriel est écrit dans le journal, préfixé `[mail:dev]`, lien compris, pour
//   pouvoir suivre le parcours sans serveur de courriel ;
// - en production, rien n'est écrit qui contienne le lien (c'est un secret) : une erreur explicite est
//   journalisée.

import nodemailer from 'nodemailer'

import type { SmtpConfig } from './config'

/** Image jointe au message et citée dans le HTML par `cid:<cid>` (signe de la marque). */
export interface InlineImage {
  filename: string
  content: Buffer
  cid: string
  contentType: string
  contentDisposition: 'inline'
}

export interface MailMessage {
  to: string
  subject: string
  text: string
  html: string
  attachments?: InlineImage[]
}

export interface Mailer {
  send(message: MailMessage): Promise<void>
}

export interface MailTransport {
  sendMail(message: MailMessage & { from: string }): Promise<unknown>
}

export interface Logger {
  info(message: string): void
  error(message: string): void
}

export interface MailerOptions {
  from: string
  smtp: SmtpConfig | null
  production: boolean
  logger?: Logger
  /** Fabrique de transport, remplaçable en test. */
  createTransport?: (smtp: SmtpConfig) => MailTransport
}

const consoleLogger: Logger = {
  info: (m) => console.info(m),
  error: (m) => console.error(m),
}

function smtpTransport(smtp: SmtpConfig): MailTransport {
  return nodemailer.createTransport({
    host: smtp.host,
    port: smtp.port,
    secure: smtp.secure,
    auth: smtp.user ? { user: smtp.user, pass: smtp.password ?? '' } : undefined,
  })
}

export function createMailer(options: MailerOptions): Mailer {
  const logger = options.logger ?? consoleLogger
  if (options.smtp) {
    const transport = (options.createTransport ?? smtpTransport)(options.smtp)
    return {
      async send(message) {
        await transport.sendMail({ ...message, from: options.from })
      },
    }
  }
  if (options.production) {
    return {
      async send(message) {
        logger.error(`[mail] SMTP non configuré (SMTP_HOST, SMTP_PORT) : courriel « ${message.subject} » non envoyé`)
      },
    }
  }
  return {
    async send(message) {
      logger.info(`[mail:dev] à ${message.to} — ${message.subject}\n${message.text}`)
    },
  }
}

/** Mémorise les courriels au lieu de les envoyer (tests). */
export function createMemoryMailer(): Mailer & { sent: MailMessage[] } {
  const sent: MailMessage[] = []
  return {
    sent,
    async send(message) {
      sent.push(message)
    },
  }
}
