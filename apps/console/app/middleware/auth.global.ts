// Garde de navigation : les pages publiques (connexion, mot de passe, invitation, page de téléchargement de
// l'agent Android `/d/<identifiant>`, ADR 0027) sont accessibles sans session ; toutes les autres l'exigent.

import { authClient } from '~/utils/auth-client'

const PUBLIC_PREFIXES = ['/login', '/forgot-password', '/reset-password', '/invitation/', '/d/']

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
})
