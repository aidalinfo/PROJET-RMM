// Toutes les routes de Better Auth : /api/auth/* (connexion, organisations, /token, /jwks…).
import { defineEventHandler, toWebRequest } from 'h3'

import { serverAuth } from '../../utils/auth'

export default defineEventHandler((event) => serverAuth().handler(toWebRequest(event)))
