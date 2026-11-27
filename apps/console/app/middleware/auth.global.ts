// Garde de navigation : les pages publiques (connexion, mot de passe, invitation) sont accessibles sans
// session ; toutes les autres l'exigent.

import { authClient } from '~/utils/auth-client'

const PUBLIC_PREFIXES = ['/login', '/forgot-password', '/reset-password', '/invitation/']

export default defineNuxtRouteMiddleware(async (to) => {
  const isPublic = PUBLIC_PREFIXES.some((p) => to.path === p || to.path.startsWith(p.endsWith('/') ? p : `${p}/`))
  const { data } = await authClient.getSession()
  if (!data && !isPublic) {
    return navigateTo({ path: '/login', query: to.fullPath !== '/' ? { redirect: to.fullPath } : {} })
  }
  if (data && (to.path === '/login' || to.path === '/forgot-password')) {
    return navigateTo('/')
  }
})
