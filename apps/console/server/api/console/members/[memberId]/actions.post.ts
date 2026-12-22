// Action d'administration sur un membre de l'organisation active (issue #315) : désactiver, réactiver,
// exiger ou réinitialiser la 2FA, exiger un nouveau mot de passe, envoyer un lien de réinitialisation,
// déconnecter ses sessions. Règles et audit : server/lib/member-admin.ts.
import { createMemberActionHandler } from '../../../../lib/member-admin'
import { serverAudit, serverAuth, serverConfig, serverMailer, serverPool } from '../../../../utils/auth'

export default createMemberActionHandler({ auth: serverAuth, pool: serverPool, audit: serverAudit, mailer: serverMailer, baseUrl: () => serverConfig().baseUrl })
