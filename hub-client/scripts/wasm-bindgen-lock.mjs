export function parseLockedWasmBindgenVersion(lockText) {
  const match = lockText.match(/name = "wasm-bindgen"\r?\nversion = "([^"]+)"/);
  return match ? match[1] : null;
}
