import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { renderSchema } from '../src/generate.ts'

describe('types générés', () => {
  it('suivent le contrat openapi.json produit par le Rust', async () => {
    const spec = readFileSync(new URL('../openapi.json', import.meta.url), 'utf8')
    const committed = readFileSync(new URL('../src/schema.ts', import.meta.url), 'utf8')
    const expected = await renderSchema(spec)
    expect(committed === expected, 'src/schema.ts périmé : pnpm --filter @rmm/api-client generate').toBe(true)
  })
})
