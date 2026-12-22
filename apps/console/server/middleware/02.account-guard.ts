// Garde des routes Nitro de la console pour les comptes à sécuriser et les appartenances désactivées
// (issue #315) : voir server/lib/account-guard.ts. Après le filtre d'IP et la garde des sessions d'agent IA.
import { createAccountGuardHandler } from '../lib/account-guard'
import { serverAuth, serverPool } from '../utils/auth'

export default createAccountGuardHandler({ auth: serverAuth, pool: serverPool })
