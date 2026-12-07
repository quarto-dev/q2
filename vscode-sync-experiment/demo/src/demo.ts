/**
 * The demo environment (DM1): one object owns the runtime directory, the hub, the terminals, the browser windows, the
 * observer, and the event log. The launcher, the scripted stories, `demo reset`, and the end-to-end tests all drive it.
 */

import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import { appendFileSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, expect, type Browser, type BrowserContext, type Page } from '@playwright/test';
import { routeMessage, StripBuffer, type Where } from './captions';
import { buildJournal, gitEnv } from './journal';
import { computeLayout, displayScale, displayWarning, fallbackScreen, layoutEventDetails, parseScreenJson, viewportFor, visibleFrameFor, type DisplaySize, type Layout, type Rect, type ScreenInfo } from './layout';
import { checkInvariants, stablePointerTexts, type Snapshot } from './invariants';
import { deriveEvents, narrate, type DemoEvent, type StatusBody } from './observer';
import { resetRunState } from './run-state';
import { missingToolAdvice, setupCommands } from './setup';
import { startTerminalServer, type TerminalServer } from './terminal-server';
import { terminalAssets, terminalPageHtml, STRIP_LINES } from './terminal-page';
import { isCompact, PERSON, vscodeSettings } from './content-scale';
import { launchVscode, type RunningVscode } from '../../e2e/helpers/launch';
import { ensureWasm } from '../../e2e/helpers/hub';
import { bindFolder, deriveWsUrl } from '../../src/core/join';
import { activeEditorText, openFile as openVscodeFile } from '../../e2e/helpers/palette';
import net from 'node:net';
import { createTypist, type PasteMode, type Typist } from './typing';
import { connectDocReader, type DocReader } from './doc-reader';
import { formatScrollFailure, scanStep, scrollDelta, wheelBursts } from './scroll';
import { collectPreviewFacts, frameHead, PageLog } from './preview-probe';
import { judgePreviewStyle } from './preview-style';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..', '..', '..');
const assets = path.join(here, '..', 'journal');
export const Q2_BINARY = process.env.Q2_BINARY ?? path.join(repoRoot, 'target', 'debug', 'q2');

/** Break `text` at spaces so no line is longer than `width` (a single longer word keeps its own line). */
export function wrapText(text: string, width: number): string {
  const lines: string[] = [];
  let line = '';
  for (const word of text.split(/\s+/).filter(Boolean)) {
    if (line && line.length + 1 + word.length > width) {
      lines.push(line);
      line = word;
    } else line = line ? `${line} ${word}` : word;
  }
  if (line) lines.push(line);
  return lines.join('\n');
}

/**
 * A short piece of the end of `text`, for finding the row that holds it. A narrow editor soft-wraps even a 64-character
 * line, and rows break at spaces, so a needle of several words can straddle two rows and match neither. The last word
 * cannot straddle; when it is too short to be distinctive, the last two words are used. The row holding the end of a
 * paragraph is also where End puts the caret.
 */
export function lastRowNeedle(text: string): string {
  const words = text.trim().split(/\s+/);
  const last = words[words.length - 1]!;
  return last.length >= 7 ? last : words.slice(-2).join(' ');
}

export type Preset = 'hub-browser' | 'hub-vscode-host' | 'hub-vscode-clone' | 'vscode-share';

export interface DemoOptions {
  preset: Preset;
  captions: Where;
  narration: Where;
  pace: 'auto' | 'key';
  dwellMs: number;
  /** No pacing, no typing delay, no captions: every check, quickly. It does not hide any window (see `headless`). */
  fast: boolean;
  /** The browser windows are not shown and not placed (default false, even in a fast run). Captions and narration still work. */
  headless?: boolean;
  /** Start the hub with `--git <value>` (E8 uses `ignore`). */
  hubGit: 'track' | 'ignore';
  /** The hub is started by typing in the host terminal (the scripted story) instead of by the launcher. */
  typedHub: boolean;
  /** A directory to use as the demo root (default: a fresh temporary one). */
  root?: string;
  /** The monitor to place windows on (index into NSScreen.screens; default 0, the main one). */
  screen: number;
  /** Simulate a display of this full size (`--display WxH`) instead of reading the real screen. */
  display?: DisplaySize;
  /** Observer poll period. */
  pollMs: number;
  /** Seed of the human typing tempo (default 1), so a recorded run repeats. */
  seed: number;
}

export const defaultOptions = (over: Partial<DemoOptions> = {}): DemoOptions => ({
  preset: 'hub-browser',
  captions: 'inline',
  narration: 'strip',
  pace: 'auto',
  dwellMs: 2500,
  fast: false,
  hubGit: 'track',
  typedHub: false,
  screen: 0,
  pollMs: 700,
  seed: 1,
  ...over,
});

export { vscodeSettings };

export const R_PAPER = 'celia-2026-tip-extension-lmm.qmd';
export const PY_PAPER = 'morel-2026-fusion-spectra.qmd';

const stripAnsi = (s: string) => s.replace(/\x1b\[[0-9;?]*[ -/]*[@-~]/g, '').replace(/\x1b\][^\x07]*\x07/g, '');

export function screenFrame(index: number, override?: DisplaySize): ScreenInfo {
  if (override) return { frame: visibleFrameFor(override), display: override, count: 1, fallback: false };
  const js = `ObjC.import('AppKit'); const ss=$.NSScreen.screens; const p=ss.objectAtIndex(0).frame; const s=ss.objectAtIndex(${index}); const f=s.frame; const v=s.visibleFrame; JSON.stringify({count:ss.count, frame:{left:v.origin.x, top:(p.size.height-(v.origin.y+v.size.height)), width:v.size.width, height:v.size.height}, display:{width:f.size.width, height:f.size.height}})`;
  let stdout: string;
  try {
    stdout = execFileSync('osascript', ['-l', 'JavaScript', '-e', js], { encoding: 'utf8' });
  } catch {
    return fallbackScreen();
  }
  return parseScreenJson(stdout, index);
}

export class Demo {
  readonly root: string;
  readonly journal: string;
  readonly logs: string;
  readonly strip = new StripBuffer(STRIP_LINES);
  hostTerminal!: TerminalServer;
  /** The guest's terminal, in presets where the guest has its own repository (`hub-vscode-clone`). */
  guestTerminal?: TerminalServer;
  /** Maurice's clone of the journal (presets with a clone guest). */
  readonly guestDir: string;
  /** The bare repository both authors push to and pull from (a stand-in for the team's remote), in `hub-vscode-clone`. */
  readonly remoteDir: string;
  vscode: { host?: RunningVscode; guest?: RunningVscode } = {};
  hubUrl = '';
  hubHttp = '';
  projectId = '';
  browser?: Browser;
  hostEditor?: { context: BrowserContext; page: Page };
  guestEditor?: { context: BrowserContext; page: Page };
  terminalPages: { context: BrowserContext; page: Page }[] = [];
  readonly typed: string[] = [];
  readonly events: { time: string; source: string; kind: string; summary: string; details: unknown }[] = [];
  private hubProc?: ChildProcess;
  private pollTimer?: NodeJS.Timeout;
  /** When the first editor window (browser or VS Code) was created; `--timeout` counts from here. */
  editorUpAt?: number;
  /** Console and network of every browser page, from the moment it opened (see `preview-probe.ts`). */
  private pageLogs = new Map<Page, PageLog>();
  /** Per browser page: when its preview was first seen unstyled, and whether that has been confirmed as lasting. */
  private unstyledSince = new Map<Page, { since: number; persisted: boolean }>();
  private factsLogged = new Set<Page>();
  private prevStatus: StatusBody | null = null;
  private prevFiles: string[] | undefined;
  private lastActivity = 0;
  private warned = new Set<string>();
  /** A violation is reported once it holds in two polls in a row (a transient state mid-swap is not a violation). */
  private seen = new Map<string, number>();
  /** Test seam: replaces the raw-Repo reader of the pointed docs. */
  docReader?: DocReader;
  private typist: Typist;
  private pointerSince = new Map<string, { text: string; since: number }>();
  private rLibrary = '';
  layout!: Layout;

  private constructor(readonly o: DemoOptions) {
    this.root = o.root ?? mkdtempSync('/tmp/ge19-demo-');
    this.journal = path.join(this.root, 'journal');
    this.logs = path.join(this.root, 'logs');
    this.guestDir = path.join(this.root, 'maurice');
    this.remoteDir = path.join(this.root, 'origin.git');
    this.typist = createTypist({ baseMs: o.fast ? 0 : 40, seed: o.seed });
  }

  /** Checks the tools, builds the runtime directory and the engine environments, starts the host terminal. */
  static async create(o: DemoOptions): Promise<Demo> {
    const d = new Demo(o);
    await d.setup();
    return d;
  }

  // ---- environment -------------------------------------------------------------------------------------------

  private which(tool: string): boolean {
    if (tool === 'q2') return existsSync(Q2_BINARY);
    const bin = tool === 'R' ? 'R' : tool;
    try {
      execFileSync('which', [bin], { stdio: 'ignore' });
      return true;
    } catch {
      return false;
    }
  }

  /** The environment of every process and terminal the demo starts (DM2, DM10). */
  env(): Record<string, string> {
    const venv = path.join(this.journal, '.venv');
    return {
      ...(gitEnv() as Record<string, string>),
      GIT_PAGER: 'cat',
      R_LIBS_USER: this.rLibrary,
      VIRTUAL_ENV: venv,
      JUPYTER_PATH: path.join(venv, 'share', 'jupyter'),
      PATH: [path.join(venv, 'bin'), path.dirname(Q2_BINARY), process.env.PATH ?? ''].join(path.delimiter),
      RUST_LOG: process.env.RUST_LOG ?? 'warn',
      // The local demo hub needs no sign-in; `q2 provide-hub` takes this token (the hub ignores it).
      QUARTO_HUB_TOKEN: 'demo',
    };
  }

  private async setup(): Promise<void> {
    const advice = missingToolAdvice((t) => this.which(t), Q2_BINARY);
    if (advice.length) throw new Error(`The demo needs more tools:\n- ${advice.join('\n- ')}`);
    for (const dir of [this.root, this.logs, this.journal, path.join(this.root, 'data')]) mkdirSync(dir, { recursive: true });
    // A reused --root (the bundle's stable <bundle>/state/<preset>) must not carry the last run's hub data or event log.
    resetRunState(this.root);
    for (const f of ['rproject.toml', 'rv.lock']) copyFileSync(path.join(assets, f), path.join(this.root, f));
    this.writeJournal();
    for (const c of setupCommands({ root: this.root, journal: this.journal })) {
      const out = execFileSync(c.cmd, c.args, { cwd: c.cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
      if (c.cmd === 'rv' && c.args[0] === 'library') this.rLibrary = path.resolve(this.root, out.trim().split('\n').pop()!.trim());
    }
    // The shell inherits a library path that must exist for R_LIBS_USER to be useful.
    if (!existsSync(this.rLibrary)) throw new Error(`rv library ${this.rLibrary} does not exist after rv sync`);
    this.hostTerminal = await startTerminalServer({
      cwd: this.journal,
      env: this.env(),
      pageHtml: (ws) => terminalPageHtml(ws, 'Myra — terminal', this.contentScale()),
      assets: terminalAssets(),
    });
    this.hostTerminal.onCommand((line) => {
      this.typed.push(line);
      this.lastActivity = Date.now();
      this.record('terminal', 'command', line, { line });
    });
    if (this.hasGuestTerminal) {
      // Maurice's clone, or (vscode-share, shared) an empty directory: his only tool there is the pasted `q2 preview` command.
      if (this.o.preset === 'vscode-share' || (this.shares && this.o.preset !== 'hub-vscode-clone')) {
        mkdirSync(this.guestDir, { recursive: true });
        if (this.o.preset === 'vscode-share') this.qhubPort = await Demo.freePort();
      }
      else this.cloneJournal();
      this.guestTerminal = await startTerminalServer({
        cwd: this.guestDir,
        env: this.env(),
        pageHtml: (ws) => terminalPageHtml(ws, 'Maurice — terminal', this.contentScale()),
        assets: terminalAssets(),
      });
      this.guestTerminal.onCommand((line) => {
        this.typed.push(line);
        this.lastActivity = Date.now();
        this.record('terminal', 'command', `(Maurice) ${line}`, { line, who: 'guest' });
      });
    }
  }

  /**
   * Maurice's clone (before it is attached to the project). The two are on different machines, so they share a bare
   * remote, as a team would: Myra's journal gets it as `origin` and tracks its branches, and Maurice clones from it.
   */
  private cloneJournal(): void {
    const git = (cwd: string | undefined, ...args: string[]) => execFileSync('git', args, { cwd, env: gitEnv(), stdio: 'ignore' });
    rmSync(this.guestDir, { recursive: true, force: true });
    rmSync(this.remoteDir, { recursive: true, force: true });
    git(undefined, 'init', '--bare', '--quiet', '--initial-branch=main', this.remoteDir);
    try {
      git(this.journal, 'remote', 'remove', 'origin');
    } catch {
      // no remote yet
    }
    git(this.journal, 'remote', 'add', 'origin', this.remoteDir);
    git(this.journal, 'push', '--quiet', '--set-upstream', 'origin', '--all');
    git(undefined, 'clone', '--quiet', this.remoteDir, this.guestDir);
  }

  terminal(who: 'host' | 'guest'): TerminalServer {
    return who === 'host' ? this.hostTerminal : this.guestTerminal!;
  }

  /** (Re)build the journal repository, keeping `.venv`. */
  private writeJournal(): void {
    for (const e of readdirSync(this.journal)) if (e !== '.venv') rmSync(path.join(this.journal, e), { recursive: true, force: true });
    buildJournal(this.journal);
  }

  // ---- logging and narration ---------------------------------------------------------------------------------

  record(source: string, kind: string, summary: string, details: unknown = {}): void {
    const e = { time: new Date().toISOString(), source, kind, summary, details };
    this.events.push(e);
    try {
      appendFileSync(path.join(this.logs, 'events.jsonl'), JSON.stringify(e) + '\n');
    } catch {
      /* logging never stops the demo */
    }
  }

  /** Route a caption, narration, or warning to the host terminal (DM3). Display only: never into the PTY. */
  say(kind: 'caption' | 'narration' | 'warning', text: string): void {
    if (this.o.fast && kind === 'caption') return;
    const r = routeMessage({ kind, text }, { captions: this.o.captions, narration: this.o.narration });
    if (r.inline) this.hostTerminal.display(`\r\x1b[2K${r.inline}\r\n$ `);
    if (r.strip) {
      this.strip.push(r.strip);
      this.hostTerminal.strip(this.strip.lines());
    }
  }

  clearStrip(): void {
    this.strip.clear();
    this.hostTerminal.strip([]);
  }

  // ---- the hub -------------------------------------------------------------------------------------------------

  /**
   * Myra shares her preview over iroh and Maurice joins with the ticket, as two machines would (`hub-browser`,
   * `hub-vscode-host`, `hub-vscode-clone`). In the first two the guest has no clone: `q2 preview --join` runs a proxy to
   * her session in his terminal. In `hub-vscode-clone` he pastes the ticket into Join Session, and the extension runs
   * that proxy and attaches his clone through it.
   */
  get shares(): boolean {
    return this.o.preset === 'hub-browser' || this.o.preset === 'hub-vscode-host' || this.o.preset === 'hub-vscode-clone';
  }

  /** Presets where Maurice has a terminal of his own. */
  get hasGuestTerminal(): boolean {
    return this.o.preset === 'hub-vscode-clone' || this.o.preset === 'vscode-share' || this.shares;
  }

  hubArgs(): string[] {
    return ['preview', ...(this.shares ? ['--share'] : []), '--no-browser', '--git', this.o.hubGit, '--ui', 'editor', '--allow-edit', '--data-dir', path.join(this.root, 'data'), '.'];
  }

  /** The command line a person (or the scripted story) types in the host terminal; the hub's output goes to a log file. */
  hubCommandLine(): string {
    return `q2 ${this.hubArgs().join(' ')} > ../logs/hub.log 2>&1 &`;
  }

  /** Start the hub from the launcher (free play). */
  async startHubProcess(): Promise<void> {
    const log = path.join(this.logs, 'hub.log');
    writeFileSync(log, '');
    const proc = spawn(Q2_BINARY, this.hubArgs(), { cwd: this.journal, env: { ...process.env, ...this.env() }, stdio: ['ignore', 'pipe', 'pipe'] });
    proc.stdout?.on('data', (c) => appendFileSync(log, c));
    proc.stderr?.on('data', (c) => appendFileSync(log, c));
    this.hubProc = proc;
    await this.waitForHub();
  }

  /** Wait for the hub's banner in `logs/hub.log` and for `/health`; sets the URLs and the project id. */
  async waitForHub(timeoutMs = 60_000): Promise<void> {
    const log = path.join(this.logs, 'hub.log');
    const deadline = Date.now() + timeoutMs;
    let url = '';
    while (Date.now() < deadline) {
      const text = existsSync(log) ? readFileSync(log, 'utf8') : '';
      const m = text.match(/→\s+(http:\/\/[^\s]+)/);
      // Under --share the banner also prints the join string, a few lines below the URL.
      const j = text.match(/q2 preview --join (q2preview[a-z0-9]+)/);
      if (m && (!this.shares || j)) {
        url = m[1]!;
        if (j) this.joinCommand = `q2 preview --join ${j[1]}`;
        break;
      }
      await new Promise((r) => setTimeout(r, 100));
    }
    if (!url) throw new Error(`the hub printed no URL${this.shares ? ' and join string' : ''} within ${timeoutMs} ms; see ${log}`);
    this.hubUrl = url;
    this.hubHttp = new URL('/', url).toString();
    for (;;) {
      try {
        const body = (await (await fetch(new URL('health', this.hubHttp))).json()) as { index_document_id: string };
        this.projectId = body.index_document_id;
        return;
      } catch {
        if (Date.now() > deadline) throw new Error('the hub did not answer /health');
        await new Promise((r) => setTimeout(r, 100));
      }
    }
  }

  async stopHub(): Promise<void> {
    if (this.hubProc) {
      const p = this.hubProc;
      this.hubProc = undefined;
      await new Promise<void>((resolve) => {
        const t = setTimeout(() => {
          p.kill('SIGKILL');
          resolve();
        }, 8000);
        p.once('exit', () => {
          clearTimeout(t);
          resolve();
        });
        p.kill('SIGTERM');
      });
    } else {
      try {
        execFileSync('pkill', ['-f', `${Q2_BINARY} preview .*${path.join(this.root, 'data')}`], { stdio: 'ignore' });
      } catch {
        /* none running */
      }
    }
    await new Promise((r) => setTimeout(r, 800));
  }

  // ---- vscode-share (DM6): a standalone q2 hub, a VS Code originator, and a pasted q2 preview command ------------------------

  qhubPort = 0;
  guestPreviewUrl = '';
  shareCommand = '';
  /** `q2 preview --join <ticket>`, as the shared hub printed it (`shares`). */
  joinCommand = '';
  private qhubProc?: ChildProcess;
  private guestPreviewProc?: ChildProcess;

  get qhubWs(): string {
    return `ws://127.0.0.1:${this.qhubPort}`;
  }

  private static freePort(): Promise<number> {
    return new Promise((resolve, reject) => {
      const srv = net.createServer();
      srv.once('error', reject);
      srv.listen(0, '127.0.0.1', () => {
        const { port } = srv.address() as net.AddressInfo;
        srv.close(() => resolve(port));
      });
    });
  }

  /** The command line typed in the host terminal: a standalone sync server on loopback, its log in a file. */
  qhubCommandLine(): string {
    return `q2 hub --no-project --port ${this.qhubPort} --data-dir ../data-hub > ../logs/qhub.log 2>&1 &`;
  }

  async waitForQhub(timeoutMs = 60_000): Promise<void> {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      try {
        await fetch(`http://127.0.0.1:${this.qhubPort}/`);
        return;
      } catch {
        if (Date.now() > deadline) throw new Error(`q2 hub did not answer on ${this.qhubPort}; see ${this.logs}/qhub.log`);
        await new Promise((r) => setTimeout(r, 150));
      }
    }
  }

  /** Free play and reset: the launcher starts the standalone hub itself. */
  async startQhubProcess(): Promise<void> {
    this.qhubPort ||= await Demo.freePort();
    const log = path.join(this.logs, 'qhub.log');
    writeFileSync(log, '');
    const proc = spawn(Q2_BINARY, ['hub', '--no-project', '--port', String(this.qhubPort), '--data-dir', path.join(this.root, 'data-hub')], {
      cwd: this.root,
      env: { ...process.env, ...this.env() },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    proc.stdout?.on('data', (c) => appendFileSync(log, c));
    proc.stderr?.on('data', (c) => appendFileSync(log, c));
    this.qhubProc = proc;
    await this.waitForQhub();
  }

  /** A pause that a viewer needs (none in `--fast`). */
  pause(ms: number): Promise<void> {
    return this.o.fast ? Promise.resolve() : new Promise((r) => setTimeout(r, ms));
  }

  /** Run a command from the palette at a human pace: open it, type the title, let it settle, accept. */
  private async paletteCommand(page: Page, title: string): Promise<void> {
    await page.bringToFront();
    await page.keyboard.press('F1');
    const input = page.locator('.quick-input-widget input.input');
    await input.waitFor({ state: 'visible' });
    await this.pause(800);
    await page.keyboard.type(`>${title}`, { delay: this.o.fast ? 0 : 70 });
    await page.locator('.quick-input-list .monaco-list-row', { hasText: title }).first().waitFor();
    await this.pause(1200);
    await page.keyboard.press('Enter');
  }

  /** Run File: Revert File in an editor window: its buffer reloads from the file on disk. */
  async revertFile(who: 'host' | 'guest'): Promise<void> {
    await this.paletteCommand(this.editorPage(who), 'File: Revert File');
    await this.pause(1500);
  }

  /** Answer the open input box by pasting `text` (a value copied from elsewhere), then accept it. */
  private async pasteInput(page: Page, text: string): Promise<void> {
    await page.locator('.quick-input-widget input.input').waitFor({ state: 'visible' });
    await this.pause(1000);
    await page.keyboard.insertText(text);
    await this.pause(1500);
    await page.keyboard.press('Enter');
  }

  /** The originator's VS Code window on the journal, with Share this folder run up to the confirmation modal. */
  async originateStart(): Promise<void> {
    await ensureWasm();
    // Already open when the story starts (play); launched here for the fast runs and the tests.
    if (!this.vscode.host) {
      const v = await launchVscode({ workspace: this.journal, env: { QUARTO_HUB_TEST_SYNC_SERVER: this.qhubWs }, settings: vscodeSettings('host', this.contentScale()) });
      this.vscode.host = v;
      this.markEditorUp();
      this.computeLayout();
      await this.placeVscode(v, this.layout.hostEditor);
    }
    const v = this.vscode.host!;
    await this.paletteCommand(v.page, 'Quarto Hub: Share this folder');
    await this.pasteInput(v.page, this.qhubWs);
    await v.page.locator('.monaco-dialog-box').waitFor({ state: 'visible', timeout: 30_000 });
  }

  /** Confirm the modal, wait for the share panel, and take the `q2 preview` command it copies. */
  async originateConfirm(): Promise<{ id: string; command: string }> {
    const v = this.vscode.host!;
    await this.pause(2500); // the dialog says what is about to be published: let it be read
    await v.page.locator('.monaco-dialog-box').getByRole('button', { name: 'Share' }).click();
    await v.app.evaluate(({ clipboard: c }) => c.writeText(''));
    const row = v.page.locator('.quick-input-list .monaco-list-row', { hasText: 'q2 preview command' });
    await row.waitFor({ timeout: 60_000 });
    await this.pause(2000);
    await row.click();
    const deadline = Date.now() + 30_000;
    let command = '';
    while (!command && Date.now() < deadline) {
      command = await v.app.evaluate(({ clipboard: c }) => c.readText());
      if (!command) await new Promise((r) => setTimeout(r, 150));
    }
    const m = /^q2 preview --hub-url (\S+) --project (\S+) --ui editor --allow-edit$/.exec(command);
    if (!m) throw new Error(`the copied command is not a q2 preview command: ${command}`);
    await v.page.keyboard.press('Escape');
    this.shareCommand = command;
    this.projectId = m[2]!;
    return { id: m[2]!, command };
  }

  /** What the guest terminal types: the copied command, without a browser window, its log in a file. */
  guestPreviewCommandLine(): string {
    if (this.shares) return `${this.joinCommand} --no-browser > ../logs/guest-preview.log 2>&1 &`;
    return `${this.shareCommand} --no-browser --data-dir ../data-guest > ../logs/guest-preview.log 2>&1 &`;
  }

  /** What Myra types to read the join string out of the hub's log (the banner went to a file, not to her screen). */
  joinStringCommandLine(): string {
    return "grep -o 'q2 preview --join q2preview[a-z0-9]*' ../logs/hub.log";
  }

  /** Free play and reset (`shares`): join as Maurice from the launcher, and open his browser on the proxy. */
  async joinGuestFromLauncher(): Promise<void> {
    const log = path.join(this.logs, 'guest-preview.log');
    writeFileSync(log, '');
    const parts = this.joinCommand.split(' ').slice(1);
    const proc = spawn(Q2_BINARY, [...parts, '--no-browser'], { cwd: this.guestDir, env: { ...process.env, ...this.env() }, stdio: ['ignore', 'pipe', 'pipe'] });
    proc.stdout?.on('data', (c) => appendFileSync(log, c));
    proc.stderr?.on('data', (c) => appendFileSync(log, c));
    this.guestPreviewProc = proc;
    await this.waitForGuestPreview();
    await this.openGuestBrowser(this.guestPreviewUrl, PY_PAPER);
  }

  async waitForGuestPreview(timeoutMs = 60_000): Promise<string> {
    const log = path.join(this.logs, 'guest-preview.log');
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      const text = existsSync(log) ? readFileSync(log, 'utf8') : '';
      const m = text.match(/→\s+(http:\/\/[^\s]+)/);
      if (m) {
        this.guestPreviewUrl = m[1]!;
        return this.guestPreviewUrl;
      }
      await new Promise((r) => setTimeout(r, 150));
    }
    throw new Error(`the guest preview printed no URL; see ${log}`);
  }

  /** Free play and reset: share silently, start the guest preview from the launcher, and open the guest's browser on it. */
  async vscodeShareAll(): Promise<void> {
    await this.originateStart();
    await this.originateConfirm();
    await openVscodeFile(this.vscode.host!.page, R_PAPER);
    const log = path.join(this.logs, 'guest-preview.log');
    writeFileSync(log, '');
    const parts = this.shareCommand.split(' ').slice(1);
    const proc = spawn(Q2_BINARY, [...parts, '--no-browser', '--data-dir', path.join(this.root, 'data-guest')], {
      cwd: this.guestDir,
      env: { ...process.env, ...this.env() },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    proc.stdout?.on('data', (c) => appendFileSync(log, c));
    proc.stderr?.on('data', (c) => appendFileSync(log, c));
    this.guestPreviewProc = proc;
    await this.waitForGuestPreview();
    await this.openGuestBrowser(this.guestPreviewUrl);
  }

  /** A page URL that names the person at that side (`?as=`, which the preview editor reads before presence starts). */
  private named(url: string, who: 'host' | 'guest'): string {
    const u = new URL(url);
    u.searchParams.set('as', PERSON[who]);
    return u.toString();
  }

  async openGuestBrowser(url: string, file = R_PAPER): Promise<void> {
    this.computeLayout();
    if (!this.guestEditor) {
      const guest = await this.window(this.layout.guestEditor);
      await this.place(guest, this.layout.guestEditor);
      this.guestEditor = guest;
      this.markEditorUp();
    }
    const { openProject, openFile } = await import('../../../q2-preview-spa/e2e/helpers/editor');
    await openProject(this.guestEditor.page, this.named(url, 'guest'));
    await openFile(this.guestEditor.page, file);
  }

  private async killProc(p: ChildProcess | undefined): Promise<void> {
    if (!p || p.exitCode !== null) return;
    await new Promise<void>((resolve) => {
      const t = setTimeout(() => {
        p.kill('SIGKILL');
        resolve();
      }, 8000);
      p.once('exit', () => {
        clearTimeout(t);
        resolve();
      });
      p.kill('SIGTERM');
    });
  }

  /** Stop the standalone hub and the guest preview, whether the launcher or the terminal started them. */
  async stopStandaloneHub(): Promise<void> {
    await this.killProc(this.guestPreviewProc);
    await this.killProc(this.qhubProc);
    this.guestPreviewProc = this.qhubProc = undefined;
    // Processes the terminal started are found by their listening ports (never by name: other demos may be running).
    const ports = [this.qhubPort, this.guestPreviewUrl ? Number(new URL(this.guestPreviewUrl).port) : 0].filter(Boolean);
    for (const port of ports) {
      try {
        const pids = execFileSync('lsof', ['-ti', `tcp:${port}`, '-sTCP:LISTEN'], { encoding: 'utf8' }).split('\n').filter(Boolean);
        for (const pid of pids) process.kill(Number(pid), 'SIGTERM');
      } catch {
        /* none listening */
      }
    }
    await new Promise((r) => setTimeout(r, 800));
  }

  // ---- windows -------------------------------------------------------------------------------------------------

  get headless(): boolean {
    return this.o.headless ?? false;
  }

  private async window(rect: Rect): Promise<{ context: BrowserContext; page: Page }> {
    this.browser ??= await chromium.launch({ headless: this.headless, args: this.headless ? [] : [`--window-size=${rect.width},${rect.height}`] });
    const context = await this.browser.newContext({ viewport: this.headless ? viewportFor(rect) : null });
    const page = await context.newPage();
    // Before any navigation: a bad first render must leave its console and network behind.
    this.pageLogs.set(page, new PageLog(page));
    return { context, page };
  }

  private async place(w: { context: BrowserContext; page: Page }, r: Rect | undefined): Promise<void> {
    if (this.headless || !r) return;
    const cdp = await w.context.newCDPSession(w.page);
    const { windowId } = (await cdp.send('Browser.getWindowForTarget')) as { windowId: number };
    await cdp.send('Browser.setWindowBounds', { windowId, bounds: { left: r.left, top: r.top, width: r.width, height: r.height, windowState: 'normal' } });
    await cdp.detach().catch(() => {});
  }

  /** Looked up once per run: the display cannot change under a story, and the warning prints once. */
  private screenInfo?: ScreenInfo;
  private layoutRecorded = false;

  /** The display scale the content sizes follow; 1 until the screen has been read. */
  contentScale(): number {
    return this.screenInfo ? displayScale(this.screenInfo.frame) : 1;
  }

  /** True on a small display, where a browser editor shows the markup or the preview, not both. */
  get compact(): boolean {
    return isCompact(this.contentScale());
  }

  /**
   * Switch a browser editor between the markup, the split and the preview, through hub-client's view toggle. A no-op
   * unless the display is compact (a wide window already shows both) and the side is a browser.
   */
  async showView(who: 'host' | 'guest', view: 'markup' | 'split' | 'preview'): Promise<void> {
    if (!this.compact || this.kinds[who] !== 'browser') return;
    const button = this.editorPage(who).getByRole('button', { name: `${view[0]!.toUpperCase()}${view.slice(1)} view`, exact: true });
    if ((await button.getAttribute('aria-pressed')) === 'true') return;
    await button.click();
    await expect(button).toHaveAttribute('aria-pressed', 'true');
  }

  computeLayout(): Layout {
    if (!this.screenInfo) {
      this.screenInfo = screenFrame(this.o.screen, this.o.display);
      if (this.screenInfo.fallback) console.warn('warning: could not read the screen size (osascript failed); assuming a 1920 by 1250 visible frame');
      const w = displayWarning(this.screenInfo.display);
      if (w) console.warn(`warning: ${w}`);
    }
    this.layout = computeLayout(this.screenInfo.frame, { guestTerminal: this.hasGuestTerminal });
    return this.layout;
  }

  /** Record the geometry of the run once, when the host terminal opens. */
  private recordLayout(): void {
    if (this.layoutRecorded || !this.screenInfo) return;
    this.layoutRecorded = true;
    const d = layoutEventDetails(this.screenInfo, this.o.screen, this.layout, displayScale(this.screenInfo.frame));
    this.record('layout', 'layout', `display ${d.display.width}x${d.display.height}, scale ${d.scale.toFixed(2)}`, d);
  }

  /** Open the host terminal window (the page the driver and a person type into). */
  async openHostTerminal(): Promise<void> {
    this.computeLayout();
    this.recordLayout();
    await this.openTerminalWindow(this.hostTerminal, this.layout.hostTerminal);
    if (this.guestTerminal) await this.openTerminalWindow(this.guestTerminal, this.layout.guestTerminal);
  }

  private async openTerminalWindow(term: TerminalServer, rect: Rect | undefined): Promise<void> {
    const w = await this.window(rect ?? this.layout.hostTerminal);
    if (this.headless) {
      await w.page.goto(term.pageUrl);
    } else {
      // A popup window has no tab strip or toolbar, so it can be as short as the layout asks (a normal window cannot
      // be shorter than about 375 points).
      const opener = w.page;
      await opener.goto('about:blank');
      const [popup] = await Promise.all([
        opener.waitForEvent('popup'),
        opener.evaluate((u) => void window.open(u, 'terminal', 'popup=yes,width=900,height=200'), term.pageUrl),
      ]);
      await popup.waitForLoadState();
      await opener.close();
      w.page = popup;
    }
    await this.place(w, rect);
    this.terminalPages.push(w);
  }

  /** The kind of editor each side has in this preset. */
  get kinds(): { host: 'browser' | 'vscode'; guest: 'browser' | 'vscode' } {
    const host = this.o.preset === 'hub-vscode-host' || this.o.preset === 'vscode-share' ? 'vscode' : 'browser';
    return { host, guest: this.o.preset === 'hub-vscode-clone' ? 'vscode' : 'browser' };
  }

  get wsUrl(): string {
    return deriveWsUrl(this.hubHttp);
  }

  /** Open the two editors on the hub: browsers, or VS Code windows (an editor-only host, a clone guest). */
  async openEditors(): Promise<void> {
    if (this.kinds.host === 'browser') {
      const host = await this.window(this.layout.hostEditor);
      await this.place(host, this.layout.hostEditor);
      this.hostEditor = host;
      this.markEditorUp();
      await this.openProject(host.page, PY_PAPER);
    } else {
      await this.openVscodeHost();
    }
    if (this.shares && this.o.preset !== 'hub-vscode-clone') {
      // The story has Maurice join with the ticket; free play and reset do it for him.
      if (!this.o.typedHub) await this.joinGuestFromLauncher();
    } else if (this.kinds.guest === 'browser') {
      if (!this.o.fast) {
        this.say('narration', 'Myra shares the hub URL with Maurice. He opens it in his browser and joins.');
        await new Promise((r) => setTimeout(r, 3500));
      }
      const guest = await this.window(this.layout.guestEditor);
      await this.place(guest, this.layout.guestEditor);
      this.guestEditor = guest;
      this.markEditorUp();
      await this.openProject(guest.page, PY_PAPER);
    } else if (!(this.o.typedHub && this.o.preset === 'hub-vscode-clone')) {
      // In the typed clone story Maurice joins at his own step, once Myra has sent him the ticket.
      await this.openVscodeGuest();
    }
  }

  private async placeVscode(v: RunningVscode, r: Rect): Promise<void> {
    await v.app.evaluate(({ BrowserWindow }, b) => {
      const w = BrowserWindow.getAllWindows()[0]!;
      w.setBounds({ x: Math.round(b.left), y: Math.round(b.top), width: Math.round(b.width), height: Math.round(b.height) });
    }, r);
  }

  /**
   * Myra's VS Code, open on her journal before any hub exists: she has been working here already. The story's hub
   * command then starts the hub, and `openVscodeHost` joins it from this same window.
   */
  async openHostVscodeEarly(): Promise<void> {
    await ensureWasm();
    const viaQhub = this.o.preset === 'vscode-share';
    // In `vscode-share` the window is the originator: it shares through the standalone hub, whose address it is launched with.
    const v = await launchVscode({ workspace: this.journal, env: viaQhub ? { QUARTO_HUB_TEST_SYNC_SERVER: this.qhubWs } : undefined, settings: vscodeSettings('host', this.contentScale()) });
    this.vscode.host = v;
    this.markEditorUp();
    await this.placeVscode(v, this.layout.hostEditor);
    await openVscodeFile(v.page, viaQhub ? R_PAPER : PY_PAPER);
  }

  /**
   * The host's VS Code: an editor-only window on the journal folder the hub serves. With a window already open, Myra
   * runs Join session and pastes the hub's URL; otherwise (reset, headless runs) the folder is bound and launched.
   */
  private async openVscodeHost(): Promise<void> {
    await ensureWasm();
    const open = this.vscode.host;
    if (open) {
      const page = open.page;
      await this.paletteCommand(page, 'Quarto Hub: Join Session');
      await this.pasteInput(page, this.hubHttp); // the URL the hub printed
      await page.locator('.quick-input-list .monaco-list-row').first().waitFor({ timeout: 60_000 });
      await this.pause(2000);
      await page.keyboard.press('Enter'); // the default offer: editor only
      const button = page.locator('.monaco-dialog-box').getByRole('button', { name: 'Use as editor only' });
      await button.waitFor({ state: 'visible', timeout: 30_000 });
      await this.pause(2000);
      await button.click();
      await page.locator('.statusbar').getByText('Quarto Hub: editor only').waitFor({ timeout: 60_000 });
      await openVscodeFile(page, PY_PAPER);
      return;
    }
    await bindFolder({ root: this.journal, indexDocId: this.projectId, syncServer: this.wsUrl, mode: 'editor-only', hubRoot: this.journal }); // the hub runs in the journal (GS-21)
    const v = await launchVscode({ workspace: this.journal, settings: vscodeSettings('host', this.contentScale()) });
    this.vscode.host = v;
    this.markEditorUp();
    await this.placeVscode(v, this.layout.hostEditor);
    await v.page.locator('.statusbar').getByText('Quarto Hub: editor only').waitFor({ timeout: 60_000 });
    await openVscodeFile(v.page, PY_PAPER);
  }

  /** The guest's VS Code: a clone of the journal attached to the project, with Maurice's terminal beside it. */
  async openVscodeGuest(): Promise<void> {
    await ensureWasm();
    // Maurice opens his own clone, not yet attached to anything, and joins Myra's session the way a user would:
    // Join Session from the palette, the ticket she sent him, and the default offer (attach this folder).
    const v = await launchVscode({ workspace: this.guestDir, settings: { ...vscodeSettings('guest', this.contentScale()), 'quartoHub.q2Path': Q2_BINARY } });
    this.vscode.guest = v;
    this.markEditorUp();
    await this.placeVscode(v, this.layout.guestEditor);
    const page = v.page;
    await this.paletteCommand(page, 'Quarto Hub: Join Session');
    await this.pasteInput(page, this.joinCommand.split(' ').pop()!); // the ticket Myra sent him
    const offer = page.locator('.quick-input-list .monaco-list-row').first();
    await offer.waitFor({ timeout: 60_000 });
    await offer.getByText('Attach this folder').waitFor({ timeout: 10_000 });
    await this.pause(2000);
    await page.keyboard.press('Enter'); // the default offer: attach this folder
    await page.locator('.statusbar').getByText('Quarto Hub: clone').waitFor({ timeout: 60_000 });
    await openVscodeFile(v.page, PY_PAPER);
  }

  /** What an editor shows right now (browser: the rendered Monaco lines; VS Code: the active editor's lines). */
  async shown(who: 'host' | 'guest'): Promise<string> {
    if (this.kinds[who] === 'vscode') return activeEditorText(this.vscode[who]!.page);
    const { shownText } = await import('../../../q2-preview-spa/e2e/helpers/editor');
    return shownText((who === 'host' ? this.hostEditor : this.guestEditor)!.page).catch(() => '');
  }

  /** Click into the editor, go to the end of the document, and type (Cmd+Down on macOS; Ctrl+End does nothing there). */
  async typeAtEnd(who: 'host' | 'guest', text: string): Promise<void> {
    const page = this.kinds[who] === 'vscode' ? this.vscode[who]!.page : (who === 'host' ? this.hostEditor : this.guestEditor)!.page;
    await page.locator(this.kinds[who] === 'vscode' ? '.editor-instance .view-lines' : '.monaco-editor .view-lines').first().click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+ArrowDown' : 'Control+End');
    await this.typeAtCaret(page, text);
  }

  private editorPage(who: 'host' | 'guest'): Page {
    return this.kinds[who] === 'vscode' ? this.vscode[who]!.page : (who === 'host' ? this.hostEditor : this.guestEditor)!.page;
  }

  /**
   * Type a new paragraph right under a heading that is on screen, so the edit shows in every pane at once (an edit
   * at the end of the document sits below the fold of the other window). The text is typed at a human tempo.
   */
  async typeUnder(who: 'host' | 'guest', heading: string, text: string): Promise<void> {
    await this.typeParagraphAt(who, heading, text);
  }

  /**
   * Type a new paragraph right after an earlier paragraph, so a reply reads below what it answers. `previous` is that
   * paragraph's text as it was typed: the new one goes after its last hard-wrapped line.
   */
  async typeAfter(who: 'host' | 'guest', previous: string, text: string): Promise<void> {
    await this.typeParagraphAt(who, lastRowNeedle(previous), text, 'row');
  }

  /**
   * Type a new paragraph after the row holding `rowNeedle`, wherever in the paper that is: the editor scrolls there first if
   * it has to. For text that continues forward from what is already written, such as a paragraph after the last one of a section.
   */
  async typeAfterRow(who: 'host' | 'guest', rowNeedle: string, text: string): Promise<void> {
    await this.typeParagraphAt(who, rowNeedle, text, 'row');
  }

  /**
   * Add `text` at the end of a paragraph, as new lines of the same paragraph (no blank line), after the row holding
   * `endNeedle`: a sentence added to what is already there.
   */
  async appendToParagraph(who: 'host' | 'guest', endNeedle: string, text: string): Promise<void> {
    const page = this.editorPage(who);
    const vs = this.kinds[who] === 'vscode';
    await this.scrollToRow(who, endNeedle);
    await page.locator(vs ? '.editor-instance .view-line' : '.monaco-editor .view-line', { hasText: endNeedle }).first().click();
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
    await this.typeAtCaret(page, text);
  }

  /**
   * Type `text` at the caret of an editor page at a human tempo, hard-wrapped at 64 columns as an author's editor would:
   * a long unbroken line runs off the pane. Every edit the stories type goes through here, so none can skip the wrapping.
   */
  private async typeAtCaret(page: Page, text: string): Promise<void> {
    const plan = this.typist.plan(wrapText(text, 64), { paste: 'none' });
    const wait = (ms: number) => (ms > 0 ? new Promise((r) => setTimeout(r, ms)) : Promise.resolve());
    await wait(plan.lead);
    for (const step of plan.steps) {
      await wait(step.wait);
      if (step.backspace) await page.keyboard.press('Backspace');
      else if (step.paste) await page.keyboard.insertText(step.text ?? '');
      else await page.keyboard.type(step.text ?? '');
    }
  }

  /** Click the first line containing `lineNeedle`, open a blank-line-separated paragraph below it, and type `text`. */
  private async typeParagraphAt(who: 'host' | 'guest', lineNeedle: string, text: string, scroll: 'top' | 'row' = 'top'): Promise<void> {
    const page = this.editorPage(who);
    const vs = this.kinds[who] === 'vscode';
    // Monaco renders only the visible lines. A heading near the top is reached by going to the top (a synced preview may
    // have scrolled this editor away from it); a row further down by scrolling to it, only if it is not already in view.
    if (scroll === 'top') await this.scrollTop(who);
    else await this.scrollToRow(who, lineNeedle);
    await page.locator(vs ? '.editor-instance .view-line' : '.monaco-editor .view-line', { hasText: lineNeedle }).first().click();
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    await this.typeAtCaret(page, text);
  }

  /** Record what each editor window shows right now (the story's end state), for the event log. */
  async recordFinalState(): Promise<void> {
    for (const who of ['host', 'guest'] as const) {
      try {
        const text = (await this.shown(who)).replace(/\s+/g, ' ');
        const where = this.kinds[who] === 'browser' ? (who === 'host' ? this.hostEditor : this.guestEditor)?.page.url() : 'vscode';
        this.record('demo', 'final-state', `${who}: ${where} shows: ${text.slice(0, 160)}`, { who, where, text: text.slice(0, 600) });
      } catch (e) {
        this.record('demo', 'final-state', `${who}: unreadable (${e instanceof Error ? e.message : e})`);
      }
    }
  }

  /**
   * Replace the first `words` words of the line containing `lineNeedle` with `text`, typed at a human tempo (a copy edit:
   * select the opening words with the keyboard, then type over them).
   */
  async replaceLead(who: 'host' | 'guest', lineNeedle: string, words: number, text: string): Promise<void> {
    const page = this.editorPage(who);
    const vs = this.kinds[who] === 'vscode';
    await this.scrollTop(who);
    await page.locator(vs ? '.editor-instance .view-line' : '.monaco-editor .view-line', { hasText: lineNeedle }).first().click();
    await page.keyboard.press('Home');
    const wordRight = process.platform === 'darwin' ? 'Alt+Shift+ArrowRight' : 'Control+Shift+ArrowRight';
    for (let i = 0; i < words; i++) {
      await page.keyboard.press(wordRight);
      if (!this.o.fast) await new Promise((r) => setTimeout(r, 350));
    }
    if (!this.o.fast) await new Promise((r) => setTimeout(r, 800)); // the selection is visible before it is replaced
    await this.typeAtCaret(page, text);
  }

  /** Open a file in an editor window (the host or guest follows along in the same document). */
  async showFile(who: 'host' | 'guest', file: string): Promise<void> {
    if (this.kinds[who] === 'vscode') return openVscodeFile(this.vscode[who]!.page, file);
    const { openFile } = await import('../../../q2-preview-spa/e2e/helpers/editor');
    await openFile(this.editorPage(who), file);
  }

  /** Scroll an editor to the top of its document (Monaco renders only the visible lines). */
  async scrollTop(who: 'host' | 'guest'): Promise<void> {
    const page = this.kinds[who] === 'vscode' ? this.vscode[who]!.page : (who === 'host' ? this.hostEditor : this.guestEditor)!.page;
    await page.locator(this.kinds[who] === 'vscode' ? '.editor-instance .view-lines' : '.monaco-editor .view-lines').first().click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+ArrowUp' : 'Control+Home');
  }

  /**
   * Bring the row holding `needle` into view, as a reader would with the wheel, and leave the editor alone if it already is.
   * Monaco renders only the rows in view, so text lower in a long paper cannot be read or clicked until then. It scrolls
   * only when it must (see `scrollDelta`): an editor that jumps to the top and back down on every call is distracting.
   */
  async scrollToRow(who: 'host' | 'guest', needle: string): Promise<void> {
    const page = this.editorPage(who);
    const vs = this.kinds[who] === 'vscode';
    const rows = page.locator(vs ? '.editor-instance .view-line' : '.monaco-editor .view-line', { hasText: needle });
    const lines = page.locator(vs ? '.editor-instance .view-lines' : '.monaco-editor .view-lines').first();
    // The visible pane, not `.view-lines` (whose box can span the whole content).
    const pane = page.locator(vs ? '.editor-instance .monaco-editor' : '.monaco-editor').first();
    // The editor's scroll offset: how far the content box sits above the visible pane (`.view-lines` moves with the scroll).
    const offsetNow = async (): Promise<number> => {
      const [l, p] = await Promise.all([lines.boundingBox({ timeout: 1000 }).catch(() => null), pane.boundingBox({ timeout: 1000 }).catch(() => null)]);
      return l && p ? Math.round(p.y - l.y) : 0;
    };
    const offsets: number[] = [];
    let ratio = 1; // how far one gesture really scrolled per pixel requested (see `scanStep`)
    const wheel = async (dy: number) => {
      await lines.hover();
      const before = await offsetNow();
      // One gesture: a burst of small events, as a hand on a wheel makes it (see `wheelBursts`).
      for (const step of wheelBursts(dy)) {
        await page.mouse.wheel(0, step);
        await new Promise((r) => setTimeout(r, 12));
      }
      await new Promise((r) => setTimeout(r, 400)); // Monaco animates wheel scrolling
      const after = await offsetNow();
      offsets.push(after);
      if (Math.abs(dy) >= 100 && after !== before) ratio = Math.max(1, Math.abs(after - before) / Math.abs(dy));
      this.record('demo', 'scroll', `${who} scrolled ${dy > 0 ? 'down' : 'up'} to ${JSON.stringify(needle)}`, { who, dy, offsetBefore: before, offsetAfter: after, ratio });
    };
    // Rows are replaced when the owner's checked-out version changes: wait until the rendered text stops changing.
    const settle = async () => {
      const text = () => page.locator(vs ? '.editor-instance .view-line' : '.monaco-editor .view-line').allInnerTexts().then((t) => t.join('\n')).catch(() => '');
      let last = await text();
      let since = Date.now();
      const start = since;
      while (Date.now() - since < 300 && Date.now() - start < 3000) {
        await new Promise((r) => setTimeout(r, 60));
        const now = await text();
        if (now !== last) {
          last = now;
          since = Date.now();
        }
      }
    };
    // The text may only just have synced: give it a moment before concluding it is far off screen.
    for (let i = 0; i < 10 && (await rows.count()) === 0; i++) await new Promise((r) => setTimeout(r, 200));
    if ((await rows.count()) === 0) await settle();
    const findRendered = async () => {
      if ((await rows.count()) > 0) return;
      // Not rendered, so far from the view: start from the top and go down, a pane at a time, until it is drawn.
      await this.scrollTop(who);
      const paneHeight = (await pane.boundingBox())?.height ?? 600;
      for (let i = 0; i < 40 && (await rows.count()) === 0; i++) await wheel(Math.max(160, scanStep(paneHeight, ratio)));
      if ((await rows.count()) === 0) {
        // The wheel scan can step over the row (VS Code in a small window, a browser editor after a replacement): let the
        // find widget reveal the match instead.
        const mod = process.platform === 'darwin' ? 'Meta' : 'Control';
        await lines.click();
        await page.keyboard.press(`${mod}+f`);
        await page.keyboard.type(needle);
        await page.keyboard.press('Enter');
        await page.keyboard.press('Escape');
        await new Promise((r) => setTimeout(r, 600));
      }
      if ((await rows.count()) === 0) {
        const stamp = Date.now();
        await page.screenshot({ path: path.join(this.logs, `scroll-failed-${who}-${stamp}.png`) }).catch(() => {});
        const report = formatScrollFailure({
          who,
          needle,
          rows: await page.locator(vs ? '.editor-instance .view-line' : '.monaco-editor .view-line').allInnerTexts().catch(() => []),
          pane: await pane.boundingBox().catch(() => null),
          offsets,
        });
        writeFileSync(path.join(this.logs, `scroll-failed-${who}-${stamp}.txt`), report + '\n');
        throw new Error(`${who} editor: no row holding ${JSON.stringify(needle)} after scrolling\n${report}`);
      }
    };
    await findRendered();
    // Drawn, but perhaps only in Monaco's overscan or at the bottom edge: move it only if it is not comfortably in view.
    // A row can be virtualized away between the count and the measure (a small window scrolls a lot), so measure with a
    // short timeout and find it again rather than waiting on a row that is gone.
    for (let i = 0; i < 8; i++) {
      const box = await rows.first().boundingBox({ timeout: 1500 }).catch(() => null);
      if (!box) {
        await findRendered();
        continue;
      }
      const delta = scrollDelta(box, (await pane.boundingBox()) ?? { y: 0, height: 0 });
      if (delta === 0) return;
      await wheel(delta);
    }
  }

  /**
   * Scroll an editor, from the top and a pane at a time, until the text it shows satisfies `found`; stays where it stops.
   * `scrollToRow` needs a row that holds the whole needle, which a narrow pane breaks (a phrase wraps over several rows),
   * and an anchor the caller may not have. Monaco renders only the rows in view, so a small window needs this where a
   * big one does not. Returns whether the text was found.
   */
  async scrollUntilShown(who: 'host' | 'guest', found: (text: string) => boolean): Promise<boolean> {
    const page = this.editorPage(who);
    const vs = this.kinds[who] === 'vscode';
    const lines = page.locator(vs ? '.editor-instance .view-lines' : '.monaco-editor .view-lines').first();
    const pane = page.locator(vs ? '.editor-instance .monaco-editor' : '.monaco-editor').first();
    const read = async () => (await this.shown(who)).replace(/\s+/g, ' ');
    if (found(await read())) return true;
    await this.scrollTop(who);
    await new Promise((r) => setTimeout(r, 600)); // Monaco redraws after the jump: a read now would be the old view
    this.record('demo', 'scroll', `${who}: scanning from the top, which shows: ${(await read()).slice(0, 100)}`, { who });
    const paneHeight = (await pane.boundingBox())?.height ?? 600;
    const offsetNow = async (): Promise<number> => {
      const [l, p] = await Promise.all([lines.boundingBox({ timeout: 1000 }).catch(() => null), pane.boundingBox({ timeout: 1000 }).catch(() => null)]);
      return l && p ? Math.round(p.y - l.y) : 0;
    };
    let ratio = 1; // how far one gesture really scrolled per pixel requested (see `scanStep`)
    let before = '';
    for (let i = 0; i < 40; i++) {
      const now = await read();
      if (found(now)) return true;
      if (now === before) break; // the wheel moved nothing: this is the bottom of the document
      before = now;
      const step = Math.max(160, scanStep(paneHeight, ratio));
      await lines.hover();
      const offsetBefore = await offsetNow();
      for (const dy of wheelBursts(step)) {
        await page.mouse.wheel(0, dy);
        await new Promise((r) => setTimeout(r, 12));
      }
      await new Promise((r) => setTimeout(r, 400)); // Monaco animates wheel scrolling
      const moved = Math.abs((await offsetNow()) - offsetBefore);
      if (moved > 0) ratio = Math.max(1, moved / step);
    }
    this.record('demo', 'scroll', `${who}: scanned down the document without finding the text`, { who });
    return false;
  }

  /** The number of swap notices an editor shows (always 0 for VS Code, which shows notifications, not this banner). */
  async notices(who: 'host' | 'guest'): Promise<number> {
    if (this.kinds[who] === 'vscode') return 0;
    const { noticeLocator } = await import('../../../q2-preview-spa/e2e/helpers/editor');
    return noticeLocator((who === 'host' ? this.hostEditor : this.guestEditor)!.page).count();
  }

  private async openProject(page: Page, file: string): Promise<void> {
    const { openProject, openFile } = await import('../../../q2-preview-spa/e2e/helpers/editor');
    try {
      await openProject(page, this.named(this.hubUrl, page === this.guestEditor?.page ? 'guest' : 'host'));
      await openFile(page, file);
      await this.showView(page === this.guestEditor?.page ? 'guest' : 'host', 'markup');
    } catch (e) {
      await page.screenshot({ path: path.join(this.logs, `open-failed-${Date.now()}.png`) }).catch(() => {});
      throw e;
    }
  }

  // ---- the observer ----------------------------------------------------------------------------------------------

  private listFiles(): string[] {
    const out: string[] = [];
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        // Engine output (knitr's .rmarkdown and *_files, jupyter's *_files) is not the owner's project content.
        if (e.name.startsWith('.') || e.name === '_site' || e.name === '__pycache__' || e.name.endsWith('_files') || e.name.endsWith('.rmarkdown')) continue;
        const p = path.join(dir, e.name);
        if (e.isDirectory()) walk(p);
        else out.push(path.relative(this.journal, p));
      }
    };
    walk(this.journal);
    return out.sort();
  }

  markEditorUp(): void {
    this.editorUpAt ??= Date.now();
  }

  startObserver(): void {
    this.pollTimer = setInterval(() => {
      void this.poll().catch(() => {});
      void this.checkPreviews().catch(() => {});
    }, this.o.pollMs);
  }

  /**
   * Is each browser editor's visible preview styled? A preview with no CSS is recorded once, with evidence, when first
   * seen, and again as `unstyled-persisted` if it is still bare two seconds later (a flash is not the same defect).
   */
  private async checkPreviews(): Promise<void> {
    for (const who of ['host', 'guest'] as const) {
      const w = who === 'host' ? this.hostEditor : this.guestEditor;
      if (!w || this.kinds[who] !== 'browser' || w.page.isClosed()) continue;
      for (const frame of w.page.frames()) {
        const facts = await collectPreviewFacts(frame);
        if (!facts || !facts.hasContent) continue;
        if (!this.factsLogged.has(w.page)) {
          this.factsLogged.add(w.page);
          this.record('preview', 'facts', `${who}: first preview facts`, { who, frameUrl: frame.url().slice(0, 200), frames: w.page.frames().length, facts });
        }
        const v = judgePreviewStyle(facts);
        const prev = this.unstyledSince.get(w.page);
        if (v.styled) {
          if (prev) this.record('preview', 'restyled', `${who}: preview is styled again`, { who, afterMs: Date.now() - prev.since });
          this.unstyledSince.delete(w.page);
        } else if (!prev) {
          this.unstyledSince.set(w.page, { since: Date.now(), persisted: false });
          const evidence = await this.captureUnstyledEvidence(who, w.page, frame, facts);
          this.record('preview', 'unstyled', `${who}: preview has no CSS (${v.reasons.join(', ')})`, { who, reasons: v.reasons, facts, evidence });
          this.say('warning', `preview unstyled (${who}): ${v.reasons.join(', ')}`);
        } else if (!prev.persisted && Date.now() - prev.since >= 2000) {
          prev.persisted = true;
          this.record('preview', 'unstyled-persisted', `${who}: preview still has no CSS after 2 s`, { who, reasons: v.reasons, facts });
        }
        break;
      }
    }
  }

  /** Screenshot, iframe head, console, and network of a page whose preview is bare, into `<root>/logs`. */
  private async captureUnstyledEvidence(who: string, page: Page, frame: import('@playwright/test').Frame, facts: unknown): Promise<Record<string, string>> {
    const stamp = `${who}-${Date.now()}`;
    const files = { screenshot: `preview-unstyled-${stamp}.png`, head: `preview-unstyled-${stamp}.head.html`, log: `preview-unstyled-${stamp}.json` };
    await page.screenshot({ path: path.join(this.logs, files.screenshot) }).catch(() => {});
    writeFileSync(path.join(this.logs, files.head), await frameHead(frame));
    const log = this.pageLogs.get(page);
    writeFileSync(path.join(this.logs, files.log), JSON.stringify({ url: page.url(), frameUrl: frame.url().slice(0, 300), facts, console: log?.console ?? [], network: log?.net ?? [] }, null, 2));
    return files;
  }

  stopObserver(): void {
    if (this.pollTimer) clearInterval(this.pollTimer);
    this.pollTimer = undefined;
  }

  clearObserver(): void {
    this.prevStatus = null;
    this.prevFiles = undefined;
    this.warned.clear();
    this.seen.clear();
    // A new hub is a new project: the reader reconnects on the next poll.
    void this.docReader?.close();
    this.docReader = undefined;
    this.pointerSince.clear();
  }

  async status(): Promise<StatusBody> {
    return (await (await fetch(new URL('api/preview/git-status', this.hubHttp))).json()) as StatusBody;
  }

  private async poll(): Promise<void> {
    // `vscode-share` has no tracking hub, so no status route: the observer then narrates files and checks invariants only.
    if (!this.hubHttp && this.o.preset !== 'vscode-share') return;
    const next: StatusBody | null = this.hubHttp ? await this.status() : null;
    const files = this.listFiles();
    const events: DemoEvent[] = next ? deriveEvents(this.prevStatus, next, { prevFiles: this.prevFiles, nextFiles: files }) : [];
    for (const e of events) {
      this.lastActivity = Date.now();
      const text = narrate(e);
      this.record('observer', e.kind, text, e.details);
      this.say('narration', text);
    }
    this.prevStatus = next ?? this.prevStatus;
    this.prevFiles = files;
    // Invariants, on the files of the hub's disk (the conflict-marker check reads every file the owner can see).
    // While git has the rebase paused, the markers on the disk are git's own, not a defect of the sync.
    const docs = (next?.paused ? [] : files)
      .filter((f) => f.endsWith('.qmd'))
      .map((f) => ({ path: f, text: readFileSync(path.join(this.journal, f), 'utf8') }));
    const quiet = !next?.pending && !next?.paused && Date.now() - this.lastActivity > 2000;
    // The hub's disk against the docs its pointers name (only when quiet, and only where a tracking hub exists).
    const hubDisk: Record<string, string> = {};
    let pointerDocs: Record<string, string> = {};
    if (quiet && this.hubHttp && this.o.preset !== 'vscode-share') {
      try {
        this.docReader ??= await connectDocReader(this.wsUrl, this.projectId);
        const current = await this.docReader.pointerTexts(docs.map((d) => d.path));
        // `q2 preview` runs the hub's periodic sync every 5 s (quarto-preview's `sync_interval_secs`), which is what writes
        // an edited doc to the disk. Only a pointed text that has held still longer than that, with margin, is compared.
        pointerDocs = stablePointerTexts(this.pointerSince, current, Date.now(), 8000);
        for (const d of docs) if (d.path in pointerDocs) hubDisk[d.path] = d.text;
      } catch {
        pointerDocs = {};
      }
    }
    const snap: Snapshot = {
      quiet,
      docs,
      hubDisk,
      pointerDocs,
      clones: this.cloneState(),
      followers: [],
    };
    const present = new Set<string>();
    for (const v of checkInvariants(snap)) {
      const key = `${v.id}:${v.summary}`;
      present.add(key);
      const n = (this.seen.get(key) ?? 0) + 1;
      this.seen.set(key, n);
      if (n < 2 || this.warned.has(key)) continue;
      this.warned.add(key);
      const details: Record<string, unknown> = {};
      if (v.id === 'disk-differs-from-pointer') {
        const m = /for (.+)$/.exec(v.summary);
        const p = m?.[1] ?? '';
        const a = snap.hubDisk[p] ?? '';
        const b = snap.pointerDocs[p] ?? '';
        let i = 0;
        while (i < a.length && i < b.length && a[i] === b[i]) i++;
        Object.assign(details, { diskLength: a.length, pointerLength: b.length, firstDifference: i, disk: a.slice(i, i + 40), pointer: b.slice(i, i + 40) });
      }
      this.record('invariant', v.id, v.summary, details);
      this.say('warning', `invariant: ${v.summary}`);
    }
    for (const k of [...this.seen.keys()]) if (!present.has(k)) this.seen.delete(k);
  }

  /** Maurice's clone, for the invariant that a clone on another branch never has its disk rewritten. */
  private cloneState(): Snapshot['clones'] {
    if (this.o.preset !== 'hub-vscode-clone' || !existsSync(path.join(this.guestDir, '.git'))) return [];
    try {
      const branchOf = (cwd: string) => execFileSync('git', ['branch', '--show-current'], { cwd, env: gitEnv(), encoding: 'utf8' }).trim();
      const branch = branchOf(this.guestDir);
      const hubBranch = branchOf(this.journal);
      let diskRewritten = false;
      if (branch !== hubBranch) {
        // Foreign content: a file whose bytes equal the hub's branch version but not this clone's own branch version.
        const changed = execFileSync('git', ['diff', '--name-only'], { cwd: this.guestDir, env: gitEnv(), encoding: 'utf8' }).split('\n').filter(Boolean);
        for (const f of changed) {
          const here = execFileSync('git', ['hash-object', f], { cwd: this.guestDir, env: gitEnv(), encoding: 'utf8' }).trim();
          const theirs = execFileSync('git', ['rev-parse', `${hubBranch}:${f}`], { cwd: this.journal, env: gitEnv(), encoding: 'utf8' }).trim();
          if (here === theirs) diskRewritten = true;
        }
      }
      return [{ name: 'Maurice\'s clone', branch, hubBranch, diskRewritten }];
    } catch {
      return [];
    }
  }

  // ---- driving the terminal ----------------------------------------------------------------------------------------

  /** Wait until the host shell shows its prompt again, after any typed command. */
  async waitPrompt(timeoutMs = 60_000, who: 'host' | 'guest' = 'host'): Promise<void> {
    const deadline = Date.now() + timeoutMs;
    let last = '';
    for (;;) {
      const o = stripAnsi(this.terminal(who).output());
      if (/\$ $/.test(o) && o === last) return;
      last = o;
      if (Date.now() > deadline) throw new Error('the shell did not return to its prompt');
      await new Promise((r) => setTimeout(r, 150));
    }
  }

  /** Wait until `re` matches the terminal's output (ANSI stripped). */
  async waitOutput(re: RegExp, who: 'host' | 'guest' = 'host', timeoutMs = 60_000): Promise<void> {
    const deadline = Date.now() + timeoutMs;
    while (!re.test(stripAnsi(this.terminal(who).output()))) {
      if (Date.now() > deadline) throw new Error(`the terminal never showed ${re}`);
      await new Promise((r) => setTimeout(r, 150));
    }
  }

  /** Type into a terminal without waiting for the shell prompt (the command asks a question, such as a consent prompt). */
  async typeNoWait(command: string, who: 'host' | 'guest' = 'host', paste?: PasteMode): Promise<void> {
    await this.terminal(who).type(command, { timing: this.typist.plan(command, { paste }) });
  }

  async type(command: string, who: 'host' | 'guest' = 'host', paste?: PasteMode): Promise<void> {
    await this.terminal(who).type(command, { timing: this.typist.plan(command, { paste }) });
    await this.waitPrompt(60_000, who);
  }

  /** Run `git` as Myra would, in the journal, without the terminal (used by checks and fixtures). */
  git(...args: string[]): string {
    return execFileSync('git', args, { cwd: this.journal, env: gitEnv(), encoding: 'utf8' });
  }

  // ---- reset (DM12) -------------------------------------------------------------------------------------------------

  async reset(): Promise<void> {
    const { resetDemo } = await import('./reset');
    await resetDemo(
      {
        stopProcesses: async () => {
          this.stopObserver();
          await this.closeVscode();
          await this.stopHub();
          await this.stopStandaloneHub();
        },
        rebuildJournal: async () => {
          // The shell must not sit inside the directory while it is rebuilt.
          // Ctrl-U first: a half-typed line (a stray key) must not turn the command into `tcd: command not found`.
          this.hostTerminal.write('\x15');
          await this.hostTerminal.type('cd ~ && cd ' + JSON.stringify(this.journal), { charDelayMs: 0 });
          await this.waitPrompt();
          this.writeJournal();
          // A fresh hub needs fresh state: the data directory keys the project id (G19).
          for (const dir of ['data', 'data-hub', 'data-guest']) rmSync(path.join(this.root, dir), { recursive: true, force: true });
          mkdirSync(path.join(this.root, 'data'), { recursive: true });
        },
        rebuildGuestClone: async () => {
          this.guestTerminal!.write('\x15');
          await this.guestTerminal!.type('cd ~ && cd ' + JSON.stringify(this.guestDir), { charDelayMs: 0 });
          await this.waitPrompt(60_000, 'guest');
          this.cloneJournal();
        },
        startHub: async () => {
          if (this.o.preset === 'vscode-share') {
            // The project id exists only once the folder is shared again; everything follows from that.
            await this.startQhubProcess();
            await this.vscodeShareAll();
          } else {
            await this.startHubProcess();
          }
          return this.projectId;
        },
        navigateBrowsers: async () => {
          if (this.o.preset === 'vscode-share') return;
          if (this.shares) {
            // The new hub printed a new ticket: Maurice joins again, and his old proxy is gone. A VS Code guest rejoins in
            // `rejoinVscode`, through Join Session.
            if (this.hostEditor) await this.openProject(this.hostEditor.page, PY_PAPER);
            if (this.kinds.guest === 'browser') await this.joinGuestFromLauncher();
            return;
          }
          for (const w of [this.hostEditor, this.guestEditor]) {
            if (!w) continue;
            await w.page.goto(this.named(this.hubUrl, w === this.guestEditor ? 'guest' : 'host'));
          }
          if (this.hostEditor) await this.openProject(this.hostEditor.page, PY_PAPER);
          if (this.guestEditor) await this.openProject(this.guestEditor.page, PY_PAPER);
        },
        // A fresh hub has a new project id (G19), so the VS Code windows are relaunched and rebound at the same place
        // (the plan's Join session route would need the share link; the relaunch is recorded as a deviation).
        rejoinVscode: async () => {
          if (this.o.preset === 'vscode-share') return;
          if (this.kinds.host === 'vscode') await this.openVscodeHost();
          if (this.kinds.guest === 'vscode') await this.openVscodeGuest();
        },
        clearObserver: async () => this.clearObserver(),
        clearStrip: async () => this.clearStrip(),
        announce: (t) => {
          this.record('demo', 'reset', t);
          this.hostTerminal.display(`\r\x1b[2K\x1b[2;3m${t}\x1b[0m\r\n$ `);
        },
      },
      { hasClone: this.o.preset === 'hub-vscode-clone', hasVscode: this.o.preset !== 'hub-browser' },
    );
    this.startObserver();
  }

  private async closeVscode(): Promise<void> {
    for (const k of ['host', 'guest'] as const) {
      await this.vscode[k]?.close().catch(() => {});
      this.vscode[k] = undefined;
    }
  }

  async stop(): Promise<void> {
    this.stopObserver();
    await this.docReader?.close();
    this.docReader = undefined;
    this.pointerSince.clear();
    await this.closeVscode();
    await this.browser?.close().catch(() => {});
    await this.stopHub();
    await this.stopStandaloneHub();
    await this.hostTerminal.close().catch(() => {});
    await this.guestTerminal?.close().catch(() => {});
  }

  /** Remove the runtime directory (tests; a person keeps theirs). */
  removeRoot(): void {
    if (process.env.DEMO_KEEP) return;
    if (existsSync(this.root) && statSync(this.root).isDirectory()) rmSync(this.root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
}
