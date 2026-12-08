/**
 * @vitest-environment jsdom
 */

import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import LocalWorkspaceGate from './LocalWorkspaceGate';

type RequestCallback = (lock: Lock | null) => void | Promise<void>;
type LockRequest = (
  name: string,
  options: LockOptions,
  callback: RequestCallback,
) => Promise<void>;

const originalLocks = Object.getOwnPropertyDescriptor(navigator, 'locks');
const workspaceLock = { name: 'q2-local-editor', mode: 'exclusive' } as Lock;

function installLocks(request: LockRequest) {
  Object.defineProperty(navigator, 'locks', {
    configurable: true,
    value: { request },
  });
}

function renderGate() {
  return render(
    <LocalWorkspaceGate>
      <div>workspace content</div>
    </LocalWorkspaceGate>,
  );
}

afterEach(async () => {
  cleanup();
  await Promise.resolve();
  if (originalLocks) {
    Object.defineProperty(navigator, 'locks', originalLocks);
  } else {
    Reflect.deleteProperty(navigator, 'locks');
  }
  vi.restoreAllMocks();
});

describe('LocalWorkspaceGate', () => {
  it('requests the origin lock exclusively and non-blockingly before mounting children', async () => {
    const request = vi.fn<LockRequest>((_name, _options, callback) =>
      Promise.resolve(callback(workspaceLock)),
    );
    installLocks(request);

    renderGate();

    expect(request).toHaveBeenCalledOnce();
    const call = request.mock.calls[0];
    expect(call?.[0]).toBe('q2-local-editor');
    expect(call?.[1].mode).toBe('exclusive');
    expect(call?.[1].ifAvailable).toBe(true);
    expect(call?.[1].signal).toBeUndefined();
    expect(await screen.findByText('workspace content')).toBeTruthy();
  });

  it('immediately refuses a second tab without mounting the workspace', async () => {
    installLocks((_name, _options, callback) => Promise.resolve(callback(null)));

    renderGate();

    const refusal = await screen.findByRole('alert');
    expect(refusal.textContent).toMatch(/already open in another tab/i);
    expect(refusal.textContent).toMatch(/only one tab/i);
    expect(screen.queryByText('workspace content')).toBeNull();
  });

  it('neutralizes a pending lock callback on cleanup without a forbidden signal option', async () => {
    let pending!: RequestCallback;
    installLocks((_name, _options, callback) => {
      pending = callback;
      return new Promise<void>(() => {});
    });

    const view = renderGate();
    view.unmount();
    await Promise.resolve();

    await expect(Promise.resolve(pending(workspaceLock))).resolves.toBeUndefined();
    expect(screen.queryByText('workspace content')).toBeNull();
  });

  it('holds the lock callback until unmount and then releases it', async () => {
    let settled = false;
    installLocks((_name, _options, callback) => {
      const request = Promise.resolve(callback(workspaceLock));
      return request.finally(() => {
        settled = true;
      });
    });

    const view = renderGate();
    expect(await screen.findByText('workspace content')).toBeTruthy();
    expect(settled).toBe(false);

    view.unmount();
    await waitFor(() => expect(settled).toBe(true));
  });

  it('fails closed when the lock request rejects', async () => {
    installLocks(() => Promise.reject(new Error('lock request failed')));

    renderGate();

    const failure = await screen.findByRole('alert');
    expect(failure.textContent).toMatch(/could not open the local workspace/i);
    expect(failure.textContent).toMatch(/reload this tab/i);
    expect(screen.queryByText('workspace content')).toBeNull();
  });

  it('fails closed with an unsupported-browser message when Web Locks is unavailable', async () => {
    Reflect.deleteProperty(navigator, 'locks');

    renderGate();

    const failure = await screen.findByRole('alert');
    expect(failure.textContent).toMatch(/browser does not support the local workspace/i);
    expect(failure.textContent).toMatch(/Web Locks API/i);
    expect(screen.queryByText('workspace content')).toBeNull();
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('survives StrictMode effect replay without self-refusal or a leaked lock', async () => {
    let held = false;
    let heldCallbacks = 0;
    const request = vi.fn<LockRequest>(
      (_name, options, callback) =>
        new Promise<void>((resolve, reject) => {
          queueMicrotask(() => {
            if (options.signal?.aborted) {
              reject(new DOMException('Aborted', 'AbortError'));
              return;
            }
            if (held) {
              Promise.resolve(callback(null)).then(resolve, reject);
              return;
            }
            held = true;
            heldCallbacks += 1;
            Promise.resolve(callback(workspaceLock)).then(
              () => {
                held = false;
                heldCallbacks -= 1;
                resolve();
              },
              (error: unknown) => {
                held = false;
                heldCallbacks -= 1;
                reject(error instanceof Error ? error : new Error(String(error)));
              },
            );
          });
        }),
    );
    installLocks(request);

    const view = render(
      <StrictMode>
        <LocalWorkspaceGate>
          <div>workspace content</div>
        </LocalWorkspaceGate>
      </StrictMode>,
    );

    expect(await screen.findByText('workspace content')).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
    expect(request).toHaveBeenCalledOnce();
    expect(held).toBe(true);
    expect(heldCallbacks).toBe(1);

    view.unmount();
    await waitFor(() => {
      expect(held).toBe(false);
      expect(heldCallbacks).toBe(0);
    });
  });

  it('does not render or mount children while acquisition is pending', () => {
    const ChildRender = vi.fn(() => <div>workspace content</div>);
    installLocks(() => new Promise<void>(() => {}));

    render(
      <LocalWorkspaceGate>
        <ChildRender />
      </LocalWorkspaceGate>,
    );

    expect(ChildRender).not.toHaveBeenCalled();
    expect(screen.queryByText('workspace content')).toBeNull();
    expect(screen.getByRole('status').textContent).toMatch(/opening local workspace/i);
  });
});
