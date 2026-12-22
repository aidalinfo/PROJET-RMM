// Garde de navigation : les pages publiques (connexion, mot de passe, invitation, inscription, page de téléchargement de
// l'agent Android `/d/<identifiant>`, ADR 0027) sont accessibles sans session ; toutes les autres l'exigent.

import { ACCOUNT_SETUP_PATH, pendingAccountRequirements, type RequirementFields } from '#shared/account-requirements'

import { authClient } from '~/utils/auth-client'

const PUBLIC_PREFIXES = ['/login', '/forgot-password', '/reset-password', '/invitation/', '/inscription', '/d/']

export default defineNuxtRouteMiddleware(async (to) => {
  // Page de téléchargement : ouverte depuis un téléphone hors de la liste d'IP de l'instance, dont elle est
  // exemptée (server/lib/download-page-exemptions.ts) ; la session n'y sert à rien et `get-session`, filtré,
  // y répondrait 403.
  if (to.path.startsWith('/d/')) return
  const isPublic = PUBLIC_PREFIXES.some((p) => to.path === p || to.path.startsWith(p.endsWith('/') ? p : `${p}/`))
  const { data } = await authClient.getSession()
  if (!data && !isPublic) {
    return navigateTo({ path: '/login', query: to.fullPath !== '/' ? { redirect: to.fullPath } : {} })
  }
  // Une connexion demandée par le fournisseur OAuth (`prompt=login`, demande signée dans l'adresse) reste
  // affichée même avec une session : elle reprend l'autorisation après la connexion.
  if (data && (to.path === '/login' || to.path === '/forgot-password') && !('sig' in to.query)) {
    return navigateTo('/')
  }
  // Compte à sécuriser (issue #315) : un administrateur exige un nouveau mot de passe ou la 2FA. Le serveur
  // refuse tout le reste (garde de Better Auth, des routes de la console, jeton sans organisation) ; ici,
  // on y mène seulement.
  if (data && !isPublic) {
    const pending = pendingAccountRequirements(data.user as RequirementFields).length > 0
    if (pending && to.path !== ACCOUNT_SETUP_PATH) return navigateTo(ACCOUNT_SETUP_PATH)
    if (!pending && to.path === ACCOUNT_SETUP_PATH) return navigateTo('/')
  }
})
