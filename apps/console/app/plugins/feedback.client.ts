// Retours vers un Feedback Hub, facultatifs (voir utils/feedback.ts) : sans configuration complète, ce
// greffon ne charge rien. Le script ne doit jamais faire tomber la console : tout est sous try/catch.
import { feedbackSetup, type FeedbackPublicConfig } from '~/utils/feedback'

interface FeedbackHandle {
  captureError(error: unknown, extra?: { type?: 'vue' | 'nuxt'; info?: string }): void
}

declare global {
  interface Window {
    AidalinfoFeedback?: { init(options: unknown): FeedbackHandle }
  }
}

export default defineNuxtPlugin((nuxtApp) => {
  const config = useRuntimeConfig().public
  const setup = feedbackSetup(config.feedback as FeedbackPublicConfig | undefined, {
    release: String(config.appVersion ?? ''),
    locale: String((nuxtApp.$i18n as { locale?: { value?: string } } | undefined)?.locale?.value ?? ''),
  })
  if (setup.status === 'invalid') console.warn(`[feedback] désactivé : ${setup.reason}`)
  if (setup.status !== 'ready') return

  const script = document.createElement('script')
  script.src = setup.scriptUrl
  script.async = true
  script.onload = () => {
    try {
      const handle = window.AidalinfoFeedback?.init(setup.options)
      if (!handle) return
      nuxtApp.hook('vue:error', (error, _instance, info) => {
        try {
          handle.captureError(error, { type: 'vue', info: typeof info === 'string' ? info : undefined })
        } catch (e) {
          console.warn('[feedback] erreur non transmise', e)
        }
      })
    } catch (e) {
      console.warn('[feedback] initialisation impossible', e)
    }
  }
  script.onerror = () => console.warn(`[feedback] script introuvable : ${setup.scriptUrl}`)
  document.head.appendChild(script)
})
