/** A document the Rust hub saved after a row 2 merge: JavaScript reads the change message and the time in seconds. */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import * as A from '@automerge/automerge';
import { describe, expect, it } from 'vitest';
import { FIXTURES, readJson } from './fixture-io.js';
import { DISCARD_CHANGE_MESSAGE } from './vocabulary.js';

describe('the hub row 2 golden document', () => {
  it('carries exactly one git:discarded change, with its time in Unix seconds', () => {
    const doc = A.load(new Uint8Array(readFileSync(join(FIXTURES, 'discard-marker', 'hub-row2.bin'))));
    const expected = readJson('discard-marker/hub-row2.json');
    const marked = A.getChangesMetaSince(doc, []).filter((c) => c.message === DISCARD_CHANGE_MESSAGE);
    expect(marked).toHaveLength(1);
    expect(expected.message).toBe(DISCARD_CHANGE_MESSAGE);
    expect(marked[0].time).toBe(expected.time);
  });
});
