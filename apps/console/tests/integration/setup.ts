// Les tests d'intégration exigent une vraie base PostgreSQL : sans DATABASE_URL, ils échouent.
if (!process.env.DATABASE_URL) {
  throw new Error("DATABASE_URL manquante : les tests d'intégration de la console exigent PostgreSQL (job à services: [postgres])")
}
