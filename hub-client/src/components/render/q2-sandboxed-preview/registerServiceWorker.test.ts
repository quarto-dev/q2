import { afterEach, describe, expect, it, vi } from 'vitest';
import { init } from '../../../../quarto-hub-sandboxed-preview/src/registerServiceWorker';

const originalServiceWorker = Object.getOwnPropertyDescriptor(navigator, 'serviceWorker');

interface TestRegistration {
  scope: string;
  active?: { postMessage: ReturnType<typeof vi.fn> };
}

function installServiceWorker({
  controller = null,
  ready = Promise.resolve({ scope: 'http://sandbox.test/' }),
}: {
  controller?: object | null;
  ready?: Promise<TestRegistration>;
} = {}) {
  const controllerListeners = new Set<() => void>();
  const serviceWorker = {
    controller: controller as object | null,
    ready,
    register: vi.fn(async () => ({ scope: 'http://sandbox.test/' })),
    addEventListener: vi.fn((type: string, listener: () => void) => {
      if (type === 'controllerchange') controllerListeners.add(listener);
    }),
    removeEventListener: vi.fn((type: string, listener: () => void) => {
      if (type === 'controllerchange') controllerListeners.delete(listener);
    }),
    fireControllerChange() {
      for (const listener of controllerListeners) listener();
      controllerListeners.clear();
    },
  };
  Object.defineProperty(navigator, 'serviceWorker', {
    configurable: true,
    value: serviceWorker,
  });
  return serviceWorker;
}

async function expectInitializationToFinish(initialized: Promise<void>) {
  await expect(
    Promise.race([
      initialized,
      new Promise<'timeout'>((resolve) => setTimeout(() => resolve('timeout'), 50)),
    ]),
  ).resolves.toBeUndefined();
}

afterEach(() => {
  if (originalServiceWorker) {
    Object.defineProperty(navigator, 'serviceWorker', originalServiceWorker);
  } else {
    Reflect.deleteProperty(navigator, 'serviceWorker');
  }
});

describe('sandbox service-worker initialization', () => {
  it('listens before registration when the page is claimed during registration', async () => {
    const serviceWorker = installServiceWorker();
    serviceWorker.register.mockImplementation(async () => {
      serviceWorker.controller = {};
      serviceWorker.fireControllerChange();
      return { scope: 'http://sandbox.test/' };
    });

    await expectInitializationToFinish(init());
    expect(serviceWorker.addEventListener).toHaveBeenCalledWith(
      'controllerchange',
      expect.any(Function),
      { once: true },
    );
    expect(serviceWorker.addEventListener.mock.invocationCallOrder[0]).toBeLessThan(
      serviceWorker.register.mock.invocationCallOrder[0],
    );
  });

  it('waits for an actual controller after the registration becomes active', async () => {
    let activate!: (registration: { scope: string }) => void;
    const ready = new Promise<{ scope: string }>((resolve) => {
      activate = resolve;
    });
    const serviceWorker = installServiceWorker({ ready });

    const initialized = init();
    let settled = false;
    void initialized.then(() => {
      settled = true;
    });
    activate({ scope: 'http://sandbox.test/' });
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(settled).toBe(false);

    serviceWorker.controller = {};
    serviceWorker.fireControllerChange();
    await expectInitializationToFinish(initialized);
  });

  it('claims an active registration when a reloaded frame has no controller', async () => {
    const active = { postMessage: vi.fn() };
    const serviceWorker = installServiceWorker({
      ready: Promise.resolve({ scope: 'http://sandbox.test/', active }),
    });

    const initialized = init();
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(active.postMessage).toHaveBeenCalledWith({ type: 'claim' });

    serviceWorker.controller = {};
    serviceWorker.fireControllerChange();
    await expectInitializationToFinish(initialized);
  });

  it('uses an already-controlled page without registering or waiting', async () => {
    const serviceWorker = installServiceWorker({ controller: {} });

    await expectInitializationToFinish(init());
    expect(serviceWorker.register).not.toHaveBeenCalled();
    expect(serviceWorker.addEventListener).not.toHaveBeenCalledWith(
      'controllerchange',
      expect.anything(),
      expect.anything(),
    );
  });
});
