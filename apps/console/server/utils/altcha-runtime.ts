// Défis ALTCHA consommés : un seul registre pour les formulaires du site et l'inscription libre, qui signent
// avec la même clé (`ALTCHA_HMAC_KEY`) ; une solution ne sert donc qu'une fois, où que ce soit. Mémoire du
// processus : la console tourne en une seule instance.
import { createUsedChallenges } from '../lib/altcha'

export const usedChallenges = createUsedChallenges()
