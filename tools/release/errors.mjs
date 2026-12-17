// Erreur attendue des outils de publication des agents (message pour l'opérateur, sans trace de pile).
// Module à part : publish-agents.mjs et public-releases.mjs en ont besoin, et ne doivent pas s'importer l'un l'autre.
export class PublishError extends Error {}
