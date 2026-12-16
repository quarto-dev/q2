#!/usr/bin/env node
/**
 * Build the WASM module for hub-client
 *
 * Uses `cargo build --target wasm32-unknown-unknown` + `wasm-bindgen` CLI
 * instead of wasm-pack, because we need `-Zbuild-std=std,panic_unwind` for
 * Lua's error handling (panic/catch_unwind replacing setjmp/longjmp).
 *
 * Requirements:
 *   - Nightly Rust with rust-src: `rustup component add rust-src`
 *   - wasm-bindgen CLI: `cargo install wasm-bindgen-cli`
 *   - wasm-opt (binaryen): `brew install binaryen` / `npm install -g binaryen`
 *   - Homebrew LLVM (macOS): `brew install llvm`
 */

import { spawn, spawnSync } from 'child_process';
import { existsSync, mkdirSync, readFileSync, rmSync } from 'fs';
import { dirname, join, resolve } from 'path';
import { fileURLToPath } from 'url';
import { platform } from 'os';
import { parseLockedWasmBindgenVersion } from './wasm-bindgen-lock.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, '../..');
const wasmCrate = join(repoRoot, 'crates', 'wasm-quarto-hub-client');

function findLlvmClang() {
  if (platform() === 'darwin') {
    const locations = [
      '/opt/homebrew/opt/llvm/bin/clang',  // Apple Silicon
      '/usr/local/opt/llvm/bin/clang',      // Intel
    ];
    for (const loc of locations) {
      if (existsSync(loc)) return loc;
    }
    console.error('Error: Homebrew LLVM not found.');
    console.error('Apple clang does not support wasm32-unknown-unknown.');
    console.error('Install LLVM with: brew install llvm');
    process.exit(1);
  }
  // On Linux, system clang typically supports wasm32
  return 'clang';
}

/**
 * Locate a wasm-opt binary: PATH first, then the Homebrew binaryen
 * locations (the formula is not always linked into the bin prefix).
 * wasm-opt -Oz shrinks the shipped WASM substantially (live-share
 * payload plan Phase 1), so it is a hard requirement, not a nice-to-have.
 */
function findWasmOpt() {
  // `npm install -g binaryen` puts a `wasm-opt.cmd` shim on PATH on Windows,
  // which spawnSync only finds through a shell (same as run() below).
  const onPath = spawnSync('wasm-opt', ['--version'], {
    encoding: 'utf-8',
    shell: platform() === 'win32',
  });
  if (!onPath.error && onPath.status === 0) return 'wasm-opt';
  if (platform() === 'darwin') {
    const locations = [
      '/opt/homebrew/opt/binaryen/bin/wasm-opt', // Apple Silicon
      '/usr/local/opt/binaryen/bin/wasm-opt',     // Intel
    ];
    for (const loc of locations) {
      if (existsSync(loc)) return loc;
    }
  }
  console.error('Error: wasm-opt (binaryen) not found.');
  console.error('Install with: brew install binaryen     (macOS)');
  console.error('              npm install -g binaryen   (any OS with node)');
  console.error('Or run: cargo dev-setup');
  process.exit(1);
}

function run(cmd, args, opts = {}) {
  return new Promise((resolve, reject) => {
    const isWindows = platform() === 'win32';
    console.log(`  $ ${cmd} ${args.join(' ')}`);
    const child = spawn(cmd, args, {
      stdio: 'inherit',
      shell: isWindows,
      ...opts,
    });
    child.on('error', reject);
    child.on('close', (code) => {
      if (code === 0) resolve();
      else reject(new Error(`${cmd} exited with code ${code}`));
    });
  });
}

/**
 * Read the wasm-bindgen version locked in the wasm crate's Cargo.lock.
 * Returns a string like "0.2.108", or null if it can't be determined.
 */
function lockedWasmBindgenVersion() {
  const lockPath = join(wasmCrate, 'Cargo.lock');
  const text = readFileSync(lockPath, 'utf-8');
  return parseLockedWasmBindgenVersion(text);
}

/**
 * Verify that the installed wasm-bindgen CLI matches the version locked in
 * Cargo.lock.  The versions must match exactly — a mismatch causes a hard
 * build error ("schema version … must exactly match").
 */
function checkWasmBindgenVersion() {
  let expected;
  try {
    expected = lockedWasmBindgenVersion();
  } catch (err) {
    const lockPath = join(wasmCrate, 'Cargo.lock');
    console.error(`Error: could not read wasm-bindgen lock file: ${lockPath}`);
    console.error(`  ${err.message}`);
    process.exit(1);
  }
  if (!expected) {
    console.error('Error: no wasm-bindgen version found in Cargo.lock.');
    console.error('The lock file format may have changed.');
    console.error('Update the parser in hub-client/scripts/wasm-bindgen-lock.mjs.');
    process.exit(1);
  }

  const result = spawnSync('wasm-bindgen', ['--version'], { encoding: 'utf-8' });
  if (result.error || result.status !== 0) {
    console.error('Error: wasm-bindgen CLI not found.');
    console.error(`Install the pinned version with:`);
    console.error(`  cargo install -f wasm-bindgen-cli --version ${expected}`);
    console.error('Or run: cargo dev-setup');
    process.exit(1);
  }

  const installed = (result.stdout || result.stderr || '').trim();
  if (!installed.includes(expected)) {
    console.error(`Error: wasm-bindgen version mismatch.`);
    console.error(`  installed: ${installed}`);
    console.error(`  required:  wasm-bindgen ${expected}  (from Cargo.lock)`);
    console.error('');
    console.error('The CLI version must exactly match the wasm-bindgen crate version.');
    console.error(`Fix with:`);
    console.error(`  cargo install -f wasm-bindgen-cli --version ${expected}`);
    console.error('Or run: cargo dev-setup');
    process.exit(1);
  }
}

async function buildWasm() {
  // CI restores this directory before the toolchain setup; see dev-docs/wasm.md.
  // A claimed restore with incomplete output is an error, never a rebuild.
  if (process.env.Q2_WASM_PREBUILT === '1') {
    const pkgDir = join(wasmCrate, 'pkg');
    for (const file of ['wasm_quarto_hub_client_bg.wasm', 'wasm_quarto_hub_client.js']) {
      const path = join(pkgDir, file);
      if (!existsSync(path)) {
        throw new Error(`Q2_WASM_PREBUILT=1 but ${path} is missing; the restore step must have failed`);
      }
    }
    console.log('Q2_WASM_PREBUILT=1: using the prebuilt crates/wasm-quarto-hub-client/pkg/, skipping the build');
    return;
  }

  checkWasmBindgenVersion();
  console.log('Building wasm-quarto-hub-client...\n');

  // Clean pkg/ directory
  const pkgDir = join(wasmCrate, 'pkg');
  if (existsSync(pkgDir)) {
    console.log('Cleaning existing pkg/ directory...');
    rmSync(pkgDir, { recursive: true });
  }
  mkdirSync(pkgDir, { recursive: true });

  // Environment for cargo build
  const env = { ...process.env };

  // Point CC to Homebrew LLVM clang (Apple clang can't target wasm32)
  const clang = findLlvmClang();
  env.CC_wasm32_unknown_unknown = clang;

  // Provide stub sysroot headers for all C dependencies (tree-sitter, lua-src, etc.)
  const wasmSysroot = join(wasmCrate, 'wasm-sysroot');
  env.CFLAGS_wasm32_unknown_unknown = `-isystem ${wasmSysroot}`;

  // Step 1: cargo build (uses .cargo/config.toml for -Zbuild-std and rustflags)
  console.log('Step 1/3: cargo build --target wasm32-unknown-unknown --release');
  await run('cargo', [
    'build',
    '--target', 'wasm32-unknown-unknown',
    '--release',
  ], { cwd: wasmCrate, env });

  // Step 2: wasm-bindgen to generate JS glue
  const wasmFile = join(
    wasmCrate,
    'target', 'wasm32-unknown-unknown', 'release',
    'wasm_quarto_hub_client.wasm',
  );

  console.log('\nStep 2/3: wasm-bindgen --target web');
  await run('wasm-bindgen', [
    '--target', 'web',
    '--out-dir', pkgDir,
    wasmFile,
  ]);

  // Step 3: wasm-opt -Oz on the bindgen output (the same order wasm-pack
  // uses). Runs on the *_bg.wasm the SPA actually ships.
  const wasmOpt = findWasmOpt();
  const bgWasm = join(pkgDir, 'wasm_quarto_hub_client_bg.wasm');
  console.log('\nStep 3/3: wasm-opt -Oz');
  await run(wasmOpt, ['-Oz', bgWasm, '-o', bgWasm]);

  console.log(`\nWASM build complete: ${pkgDir}/`);
}

// Main
buildWasm()
  .then(() => process.exit(0))
  .catch((err) => {
    console.error('\nBuild failed:', err.message);
    process.exit(1);
  });
