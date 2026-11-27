// pnpm --filter @rmm/api-client generate : réécrit src/schema.ts depuis openapi.json.

import { readFileSync, writeFileSync } from 'node:fs'
import { renderSchema } from '../src/generate.ts'

const spec = readFileSync(new URL('../openapi.json', import.meta.url), 'utf8')
writeFileSync(new URL('../src/schema.ts', import.meta.url), await renderSchema(spec))
