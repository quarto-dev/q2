import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { parseLockedWasmBindgenVersion } from '../../scripts/wasm-bindgen-lock.mjs';

const lockText = `[[package]]
name = "wasm-bindgen-macro"
version = "0.2.999"

[[package]]
name = "wasm-bindgen"
version = "0.2.114"
`;

describe('parseLockedWasmBindgenVersion', () => {
  it('reads the wasm-bindgen package after a similarly named package', () => {
    expect(parseLockedWasmBindgenVersion(lockText)).toBe('0.2.114');
  });

  it('reads a lock file with CRLF line endings', () => {
    expect(parseLockedWasmBindgenVersion(lockText.replaceAll('\n', '\r\n'))).toBe('0.2.114');
  });

  it('returns null when no wasm-bindgen package is present', () => {
    const withoutWasmBindgen = `[[package]]
name = "wasm-bindgen-macro"
version = "0.2.999"
`;
    expect(parseLockedWasmBindgenVersion(withoutWasmBindgen)).toBeNull();
    expect(parseLockedWasmBindgenVersion('')).toBeNull();
  });

  it('reads the real wasm crate lock file', () => {
    const lockPath = new URL('../../../crates/wasm-quarto-hub-client/Cargo.lock', import.meta.url);
    const version = parseLockedWasmBindgenVersion(readFileSync(lockPath, 'utf8'));
    expect(version).toMatch(/^\d+\.\d+\.\d+$/);
  });
});
