// Génère les types TypeScript du contrat OpenAPI produit par le Rust (crates/server-api). Partagé par
// le script `generate` et par le test qui vérifie que `src/schema.ts` est à jour.

import openapiTS, { astToString } from 'openapi-typescript'

export const HEADER = `// Généré depuis openapi.json (contrat produit par crates/server-api). Ne pas modifier à la main.
// Régénérer : pnpm --filter @rmm/api-client generate

`

export async function renderSchema(spec: string): Promise<string> {
  const ast = await openapiTS(JSON.parse(spec))
  return HEADER + astToString(ast)
}
