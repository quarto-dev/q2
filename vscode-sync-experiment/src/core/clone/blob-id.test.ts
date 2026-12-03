import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import { diskIsBlob, gitBlobId } from './blob-id';

const dir = mkdtempSync(path.join(tmpdir(), 'blob-id-'));
afterAll(() => rmSync(dir, { recursive: true, force: true }));
// core.autocrlf=false: a Windows runner defaults to true, and hash-object would hash the converted bytes
const git = (...args: string[]) => execFileSync('git', ['-c', 'core.autocrlf=false', ...args], { cwd: dir, encoding: 'utf8' }).trim();
git('init', '-q');

function viaGit(bytes: Uint8Array): string {
  const f = path.join(dir, 'f.bin');
  writeFileSync(f, bytes);
  return git('hash-object', '--no-filters', f);
}

describe('gitBlobId', () => {
  const cases: [string, Uint8Array][] = [
    ['an LF text', Buffer.from('one\ntwo\n')],
    ['a CRLF text', Buffer.from('one\r\ntwo\r\n')],
    ['a binary file', Uint8Array.from([0, 255, 13, 10, 0, 7, 128])],
    ['an empty file', new Uint8Array()],
  ];
  for (const [name, bytes] of cases) {
    it(`matches git hash-object for ${name}`, () => {
      expect(gitBlobId(bytes)).toBe(viaGit(bytes));
    });
  }
});

describe('diskIsBlob', () => {
  const lf = Buffer.from('one\ntwo\n');
  const crlf = Buffer.from('one\r\ntwo\r\n');
  it('is true for the exact bytes', () => {
    expect(diskIsBlob(lf, viaGit(lf))).toBe(true);
    expect(diskIsBlob(crlf, viaGit(crlf))).toBe(true);
  });
  it('is true for a CRLF disk of an LF blob', () => {
    expect(diskIsBlob(crlf, viaGit(lf))).toBe(true);
  });
  it('is false for an LF disk of a CRLF blob', () => {
    expect(diskIsBlob(lf, viaGit(crlf))).toBe(false);
  });
  it('is false for different bytes', () => {
    expect(diskIsBlob(Buffer.from('other\n'), viaGit(lf))).toBe(false);
  });
});
