/**
 * Page helpers for the `--ui editor` (hub-client embed) and viewer specs of the git-epochs scenarios (GE-13).
 * `openProject`, `treeItem`, and `editorText` are the ones `embed-import.spec.ts` defines inline (that spec is not
 * edited); the rest are new.
 */

import { expect, type Locator, type Page } from '@playwright/test';

/** A file or folder row; a folder's accessible name starts with its disclosure arrow. */
export const treeItem = (page: Page, name: string | RegExp): Locator =>
  page
    .getByRole('treeitem', {
      name: typeof name === 'string' ? new RegExp(`^(?:[▶▼]\\s*)?${name.replace(/\./g, '\\.')}`) : name,
    })
    .first();

export const editorText = (page: Page): Locator => page.locator('.monaco-editor .view-lines').first();

/** Open the editor at `url` and wait for the file tree to show `file` (the first load boots the WASM). */
export async function openProject(page: Page, url: string, file = 'index.qmd'): Promise<void> {
  await page.goto(url);
  await expect(treeItem(page, file)).toBeVisible({ timeout: 90_000 });
}

/**
 * Make the file tree clickable. Below hub-client's 900px breakpoint the sidebar is an off-canvas drawer, and its rows are
 * inert until the header's sidebar toggle opens it (a half-width window on a 1440-point display is 720 wide). Wide
 * windows show the tree already, so the toggle reads `aria-expanded="true"` and nothing is clicked.
 */
export async function revealTree(page: Page): Promise<boolean> {
  const toggle = page.getByRole('button', { name: 'Toggle sidebar' });
  if ((await toggle.count()) > 0 && (await toggle.first().getAttribute('aria-expanded')) === 'false') {
    await toggle.first().click();
    await expect(toggle.first()).toHaveAttribute('aria-expanded', 'true');
    return true;
  }
  return false;
}

/**
 * Close the sidebar again after `revealTree` opened it: the drawer is a modal overlay that covers the editor and the
 * toggle, and Escape is how it closes (`useSidebarDrawer`).
 */
async function hideTree(page: Page): Promise<void> {
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'Toggle sidebar' }).first()).toHaveAttribute('aria-expanded', 'false');
}

/** Open a file in the editor by its tree row and wait for the editor to mount. */
export async function openFile(page: Page, name: string): Promise<void> {
  const opened = await revealTree(page);
  await treeItem(page, name).click();
  await expect(page.locator('.monaco-editor').first()).toBeVisible({ timeout: 30_000 });
  if (opened) await hideTree(page);
}

/** Put the caret at the end of the document and type `text` (Monaco takes real key events). */
export async function typeInEditor(page: Page, text: string): Promise<void> {
  await page.locator('.monaco-editor .view-lines').first().click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.type(text);
}

/** The aggregate replaced-file notice (`role="status"`, GE-7). Present only while a notice is showing. */
export const noticeLocator = (page: Page): Locator => page.getByTestId('swap-notice');

/** The single-file discard notice (`data-testid="discard-notice"`, GS-11): the owner discarded this file's changes. */
export const discardNoticeLocator = (page: Page): Locator => page.getByTestId('discard-notice');

/** The paused-for-git indicator: the preview SPA's banner, or hub-client's `PausedForGitBanner`. */
export const pausedIndicator = (page: Page): Locator =>
  page.locator('[data-testid="paused-banner"], .paused-for-git-banner');

/**
 * The text Monaco shows now, with its non-breaking spaces normalized. Monaco recycles its line elements, so DOM order is
 * not reading order after an edit; the lines are put in order by their `top` offset.
 */
export async function shownText(page: Page): Promise<string> {
  const lines = await editorText(page)
    .locator('.view-line')
    .evaluateAll((els) =>
      els
        .map((e) => ({ top: parseFloat((e as HTMLElement).style.top || '0'), text: e.textContent ?? '' }))
        .sort((a, b) => a.top - b.top)
        .map((l) => l.text),
    );
  return lines.map((l) => l.replace(/\u00a0/g, ' ')).join('\n');
}

/** The rendered preview inside the viewer's iframe(s): its `body` text, or '' while nothing is mounted. */
export async function previewBodyText(page: Page): Promise<string> {
  for (const frame of page.frames()) {
    if (frame === page.mainFrame()) continue;
    const text = await frame.locator('body').innerText().catch(() => '');
    if (text.trim() !== '') return text;
  }
  return '';
}

export interface GitStatusBody {
  tracking: boolean;
  paused: boolean;
  pending: boolean;
  markers: string[];
  decisions: { kind: string; time_ms: number; files: string[]; row: string; arrival: string | null }[];
}

/** The decisions of `status` that are `discarded`, and whether a `flipped` decision follows the last of them. */
export function discardOutcome(status: GitStatusBody): { discarded: GitStatusBody['decisions']; flippedAfter: boolean } {
  const discarded = status.decisions.filter((d) => d.kind === 'discarded');
  const last = status.decisions.map((d) => d.kind).lastIndexOf('discarded');
  return { discarded, flippedAfter: status.decisions.slice(last + 1).some((d) => d.kind === 'flipped') };
}

/** `GET /api/preview/git-status` on the hub at `baseUrl`. */
export async function gitStatus(baseUrl: string): Promise<GitStatusBody> {
  const res = await fetch(new URL('api/preview/git-status', baseUrl));
  return (await res.json()) as GitStatusBody;
}
