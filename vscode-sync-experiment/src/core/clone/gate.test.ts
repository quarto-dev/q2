/** The clone gate through its public methods, with a fake git probe and a manual clock. */
import { NUMBERS, type DecisionAction } from '@quarto/quarto-git-epochs';
import { describe, expect, it } from 'vitest';
import { FakeGitProbe, ManualClock } from '../test-support';
import { CloneGate } from './gate';

async function setup() {
  const clock = new ManualClock();
  const probe = new FakeGitProbe(clock);
  const decisions: DecisionAction[] = [];
  const gate = new CloneGate({
    probe,
    clock,
    log: () => {},
    diskDiffersFromSynced: () => [],
    isOwnWrite: () => false,
    onDecision: async (a) => void decisions.push(a),
  });
  await gate.start();
  return { clock, probe, gate, decisions };
}

describe('CloneGate.requestDecision', () => {
  it('closes the gate and calls onDecision once after the quiet window, with no reflog change', async () => {
    const { clock, gate, decisions } = await setup();
    expect(gate.isClosed()).toBe(false);
    gate.requestDecision();
    expect(gate.isClosed()).toBe(true);
    await clock.advance(NUMBERS.quietWindowMs - 1);
    expect(decisions).toHaveLength(0);
    expect(gate.isClosed()).toBe(true);
    await clock.advance(NUMBERS.controllerTickPendingMs + 1);
    expect(decisions).toHaveLength(1);
    expect(decisions[0]!.reflog).toEqual([]);
    expect(gate.isClosed()).toBe(false);
    await clock.advance(NUMBERS.quietWindowMs * 5);
    expect(decisions).toHaveLength(1);
    gate.dispose();
  });
});
