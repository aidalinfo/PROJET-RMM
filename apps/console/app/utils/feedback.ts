// Retours et erreurs vers un Feedback Hub (facultatif). Aucune dépendance au SDK : le script autonome
// `feedback.global.js` est chargé à l'exécution depuis l'URL configurée, seulement si la configuration
// est complète. Sans elle, rien n'est chargé et rien ne sort de la console : la construction reste
// hors ligne et l'instance démarre comme avant (docs/exploitation/feedback.md).
import { PRODUCT_NAME } from '#shared/brand'

/** `runtimeConfig.public.feedback` (variables `NUXT_PUBLIC_FEEDBACK_*`). */
export interface FeedbackPublicConfig {
  endpoint?: string
  projectKey?: string
  scriptUrl?: string
  activation?: string
}

/** Sous-ensemble des options d'`AidalinfoFeedback.init` utilisé par la console (identité déclarée). */
export interface FeedbackInitOptions {
  endpoint: string
  projectKey: string
  app: { name: string; release?: string; source: 'static' }
  activation: 'always' | 'query'
  locale: 'fr' | 'en'
}

export type FeedbackSetup =
  | { status: 'disabled' }
  | { status: 'invalid'; reason: string }
  | { status: 'ready'; scriptUrl: string; options: FeedbackInitOptions }

const REQUIRED = ['endpoint', 'projectKey', 'scriptUrl'] as const

function httpUrl(value: string): boolean {
  try {
    const url = new URL(value)
    return url.protocol === 'https:' || url.protocol === 'http:'
  } catch {
    return false
  }
}

/**
 * Ce que le greffon doit faire de la configuration : rien (aucune variable), le signaler (configuration
 * partielle ou invalide, pour qu'une faute de frappe ne coupe pas les retours en silence), ou charger le
 * script. La barre ne s'ouvre qu'après une visite avec `?feedback=1`, sauf `activation: 'always'`.
 */
export function feedbackSetup(config: FeedbackPublicConfig | undefined, context: { release?: string; locale?: string }): FeedbackSetup {
  const values = {
    endpoint: String(config?.endpoint ?? '').trim().replace(/\/+$/, ''),
    projectKey: String(config?.projectKey ?? '').trim(),
    scriptUrl: String(config?.scriptUrl ?? '').trim(),
  }
  const present = REQUIRED.filter((name) => values[name])
  if (present.length === 0) return { status: 'disabled' }
  const missing = REQUIRED.filter((name) => !values[name])
  if (missing.length) return { status: 'invalid', reason: `configuration partielle, manque : ${missing.join(', ')}` }
  if (!httpUrl(values.endpoint)) return { status: 'invalid', reason: 'endpoint doit être une URL http(s) absolue' }
  if (!httpUrl(values.scriptUrl)) return { status: 'invalid', reason: 'scriptUrl doit être une URL http(s) absolue' }
  const activation = String(config?.activation ?? '').trim() || 'query'
  if (activation !== 'query' && activation !== 'always') return { status: 'invalid', reason: 'activation doit valoir query ou always' }
  return {
    status: 'ready',
    scriptUrl: values.scriptUrl,
    options: {
      endpoint: values.endpoint,
      projectKey: values.projectKey,
      app: { name: PRODUCT_NAME, ...(context.release ? { release: context.release } : {}), source: 'static' },
      activation,
      locale: context.locale === 'en' ? 'en' : 'fr',
    },
  }
}
