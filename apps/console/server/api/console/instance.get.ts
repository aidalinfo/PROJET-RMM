// Ce que la console sait de l'instance (écran « Serveur ») : version, comptes, certificat TLS public.
// Administrateur de l'instance seulement. Voir server/lib/instance-info.ts.
import { createInstanceInfoHandler, probeTlsCertificate, type TlsCertificateInfo } from '../../lib/instance-info'
import { serverAuth, serverConfig, serverPool } from '../../utils/auth'

// Le certificat change au plus quelques fois par trimestre : une lecture toutes les 10 minutes suffit.
const TLS_TTL_MS = 10 * 60 * 1000
let tlsCache: { at: number; info: Promise<TlsCertificateInfo> } | null = null

function tls(): Promise<TlsCertificateInfo> {
  if (!tlsCache || Date.now() - tlsCache.at > TLS_TTL_MS) {
    tlsCache = { at: Date.now(), info: probeTlsCertificate(serverConfig().baseUrl, process.env.RMM_CONSOLE_TLS_PROBE?.trim() || null) }
  }
  return tlsCache.info
}

export default createInstanceInfoHandler({
  auth: serverAuth,
  pool: serverPool,
  info: () => {
    const config = serverConfig()
    return {
      version: String(useRuntimeConfig().public.appVersion ?? ''),
      production: config.production,
      smtpConfigured: config.smtp !== null,
      billingConfigured: config.billing !== null,
      mcpEnabled: !!process.env.RMM_MCP_RESOURCE?.trim(),
    }
  },
  tls,
})
