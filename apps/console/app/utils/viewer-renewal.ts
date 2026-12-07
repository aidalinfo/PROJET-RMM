// Renouvellement de l'autorisation d'une jambe spectateur du relais (#99 ;
// crates/server-relay/src/authority.rs, crates/server-relay/README.md).
//
// Le relais ferme une jambe dont l'autorisation (celle du jeton présenté à l'ouverture : 5 min, plus
// 10 s de tolérance) arrive à échéance sans jeton neuf. La console vérifie régulièrement son jeton
// (cache renouvelé 30 s avant l'expiration, utils/token-cache.ts) et envoie sur la jambe, en texte,
// chaque jeton **nouveau** : `{"type":"renew","token":"<jwt>"}`. Le relais le fait revérifier par
// l'API (rôle relu, organisation, liste d'IP, capacité) : un technicien retiré, rétrogradé ou banni
// perd la session au plus tard à l'échéance du jeton qu'il tenait.

/** Période de vérification du jeton : un jeton neuf part au plus 20 s après son émission. */
export const RENEWAL_CHECK_MS = 20_000

const OPEN = 1

/** Ce dont le renouvellement a besoin d'une jambe. */
export interface RenewableSocket {
  readonly readyState: number
  send(data: string): void
}

export interface RenewalOptions {
  socket: RenewableSocket
  getToken: () => Promise<string>
  /** Jeton présenté à l'ouverture de la jambe : pas renvoyé. */
  initialToken: string
  intervalMs?: number
  /** Échec d'obtention d'un jeton : la prochaine vérification réessaie, le relais ferme à l'échéance. */
  onError?: (error: unknown) => void
}

export interface LegRenewal {
  stop(): void
}

/** Trame texte de renouvellement. */
export function renewalMessage(token: string): string {
  return JSON.stringify({ type: 'renew', token })
}

/** Démarre le renouvellement d'une jambe ouverte ; `stop()` à sa fin. */
export function startRenewal(options: RenewalOptions): LegRenewal {
  let last = options.initialToken
  let stopped = false
  const check = async () => {
    let token: string
    try {
      token = await options.getToken()
    } catch (error) {
      options.onError?.(error)
      return
    }
    if (stopped || token === last || options.socket.readyState !== OPEN) return
    options.socket.send(renewalMessage(token))
    last = token
  }
  const timer = setInterval(() => void check(), options.intervalMs ?? RENEWAL_CHECK_MS)
  return {
    stop() {
      stopped = true
      clearInterval(timer)
    },
  }
}
