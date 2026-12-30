// Browser stand-in for `node:module`. emil.js's core reaches for
// `createRequire` only to load sanitize-html, on its sanitizing path, which
// the Quarto preview does not use (the deck is the author's own document).
export function createRequire() {
  return () => {
    throw new Error('sanitize-html is not part of the browser build of emil.js');
  };
}
