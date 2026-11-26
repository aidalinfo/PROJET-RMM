import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { PROTOCOL_VERSION } from '../src/index'

describe('PROTOCOL_VERSION', () => {
  it('suit la version déclarée par le crate Rust', () => {
    const rust = readFileSync(new URL('../../../crates/protocol/src/lib.rs', import.meta.url), 'utf8')
    const match = rust.match(/pub const PROTOCOL_VERSION: u16 = (\d+);/)
    expect(match?.[1]).toBe(String(PROTOCOL_VERSION))
  })
})
