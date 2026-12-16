export function parseLockedWasmBindgenVersion(lockText) {
  const match = lockText.match(/name = "wasm-bindgen"\nversion = "([^"]+)"/);
  return match ? match[1] : null;
}
