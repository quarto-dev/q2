// PROBE, do not merge (bd-jwxyumy8): fault injection for the Firefox harness
// sharding probe. Sorts after every other harness spec, so it lands in the
// last shard (2/2); it fails on purpose in Firefox only (the Chromium leg
// must stay green so the workflow does) and needs no page or web server.
import { expect, test } from '@playwright/test';

test('PROBE fault injection: fails on purpose', ({}, info) => {
  test.skip(info.project.name !== 'firefox', 'the fault is Firefox-only');
  expect('probe').toBe('a deliberate failure');
});
