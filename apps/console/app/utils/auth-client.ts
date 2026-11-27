// Client Better Auth de la console (mêmes rôles que le serveur : shared/access.ts).
import { adminClient, jwtClient, organizationClient, twoFactorClient } from 'better-auth/client/plugins'
import { createAuthClient } from 'better-auth/vue'

import { ac, roles } from '#shared/access'

export const authClient = createAuthClient({
  plugins: [
    organizationClient({ ac, roles }),
    adminClient(),
    twoFactorClient({
      onTwoFactorRedirect() {
        void navigateTo('/login/two-factor')
      },
    }),
    jwtClient(),
  ],
})
