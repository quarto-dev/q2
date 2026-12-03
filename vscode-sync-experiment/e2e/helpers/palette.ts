import type { Page } from '@playwright/test';

/** Run a command from the command palette by its title. */
export async function runCommand(page: Page, title: string): Promise<void> {
  await page.keyboard.press('F1');
  const input = page.locator('.quick-input-widget input.input');
  await input.waitFor({ state: 'visible' });
  await input.fill(`>${title}`);
  // Wait for the list to settle on the command before accepting it.
  await page.locator('.quick-input-list .monaco-list-row', { hasText: title }).first().waitFor();
  await page.keyboard.press('Enter');
}

/** Type into the open input box (the one a command asked a question with) and accept it. */
export async function fillInputBox(page: Page, text: string): Promise<void> {
  const input = page.locator('.quick-input-widget input.input');
  await input.waitFor({ state: 'visible' });
  await input.fill(text);
  await page.keyboard.press('Enter');
}

/** Open a file in the workspace by name through Quick Open. */
export async function openFile(page: Page, name: string): Promise<void> {
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+P' : 'Control+P');
  const input = page.locator('.quick-input-widget input.input');
  await input.waitFor({ state: 'visible' });
  await input.fill(name);
  await page.locator('.quick-input-list .monaco-list-row', { hasText: name }).first().waitFor();
  await page.keyboard.press('Enter');
}

/**
 * The text of the active editor, as rendered (lines joined with \n). Reads each rendered line's `textContent` in
 * order of its vertical position: Monaco reuses and reorders line nodes as the document changes, and `innerText` can
 * come back empty for a line it has just redrawn, so a paragraph typed across several lines read back with gaps.
 */
export async function activeEditorText(page: Page): Promise<string> {
  const lines = await page.locator('.editor-instance .view-lines .view-line').evaluateAll((els) =>
    els
      .map((e) => ({ top: parseFloat((e as HTMLElement).style.top || '0'), text: e.textContent ?? '' }))
      .sort((a, b) => a.top - b.top)
      .map((l) => l.text),
  );
  // Monaco renders spaces as non-breaking spaces.
  return lines.map((l) => l.replace(/\u00a0/g, ' ')).join('\n');
}

/** The notification toasts of a VS Code window (the one reader the specs share). */
export const toasts = (page: Page) => page.locator('.notifications-toasts');

/** The toasts' text, or the empty string when no toast is on screen. */
export async function toastText(page: Page): Promise<string> {
  return (await toasts(page).innerText().catch(() => '')) ?? '';
}
