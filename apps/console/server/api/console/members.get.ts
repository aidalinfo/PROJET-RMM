// Membres de l'organisation active, avec l'état de la double authentification et la dernière connexion
// (colonnes du tableau « Utilisateurs » de la maquette). L'organisation vient de la session (C1).
import { createMembersHandler } from '../../lib/console-handlers'
import { serverAuth, serverPool } from '../../utils/auth'

export default createMembersHandler({ auth: serverAuth, pool: serverPool })
