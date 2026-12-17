import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { SyncClient } from '@quarto/quarto-sync-client';
import * as automergeSync from './automergeSync';
import { vfsClear } from './wasmRenderer';

vi.mock('./wasmRenderer', () => ({
  vfsAddFile: vi.fn(),
  vfsAddBinaryFile: vi.fn(),
  vfsRemoveFile: vi.fn(),
  vfsClear: vi.fn(),
  initWasm: vi.fn().mockResolvedValue(undefined),
  isWasmReady: vi.fn(() => true),
}));

function clientStub() {
  return {
    disconnect: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
    flush: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
  };
}

beforeEach(() => {
  automergeSync._resetForTesting();
  vi.clearAllMocks();
});

describe('automergeSync durability forwarding', () => {
  it('forwards flushing disconnect options and delegates flush to the same client', async () => {
    const client = clientStub();
    automergeSync._setClientForTesting(client as unknown as SyncClient);

    await automergeSync.disconnect({ flush: true });
    await (automergeSync as unknown as { flush(): Promise<void> }).flush();

    expect(client.disconnect).toHaveBeenCalledWith({ flush: true });
    expect(client.flush).toHaveBeenCalledOnce();
  });

  it('keeps ordinary disconnect argument-free', async () => {
    const client = clientStub();
    automergeSync._setClientForTesting(client as unknown as SyncClient);

    await automergeSync.disconnect();

    expect(client.disconnect).toHaveBeenCalledWith();
  });

  it('does not let a superseded flushing disconnect clear a newly connected project VFS', async () => {
    const client = {
      ...clientStub(),
      connect: vi.fn().mockResolvedValue([]),
    };
    let finishDisconnect!: () => void;
    client.disconnect.mockImplementation(() => new Promise<void>((resolve) => {
      finishDisconnect = resolve;
    }));
    automergeSync._setClientForTesting(client as unknown as SyncClient);

    const disconnecting = automergeSync.disconnect({ flush: true });
    await vi.waitFor(() => expect(client.disconnect).toHaveBeenCalledOnce());
    await automergeSync.connect('local://browser', 'automerge:new-project');
    vi.mocked(vfsClear).mockClear();
    finishDisconnect();
    await disconnecting;

    expect(vfsClear).not.toHaveBeenCalled();
  });

  it('does not clear the VFS when a flushing disconnect rejects', async () => {
    const client = clientStub();
    client.disconnect.mockRejectedValue(new Error('flush failed'));
    automergeSync._setClientForTesting(client as unknown as SyncClient);

    await expect(automergeSync.disconnect({ flush: true })).rejects.toThrow('flush failed');

    expect(vfsClear).not.toHaveBeenCalled();
  });
});
