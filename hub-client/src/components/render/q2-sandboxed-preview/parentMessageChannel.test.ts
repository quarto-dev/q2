import { describe, expect, it, vi } from 'vitest';
import { createParentMessageChannel } from '../../../../quarto-hub-sandboxed-preview/src/parentMessageChannel';

function setup() {
  const parent = { postMessage: vi.fn() } as unknown as Window;
  const channel = createParentMessageChannel(() => parent);
  const event = (source: Window | null, origin: string, data: unknown = { type: 'UPDATE_AST' }) =>
    ({ source, origin, data }) as MessageEvent;
  return { parent, channel, event };
}

describe('sandbox parent message channel', () => {
  it('allows only the initial data-free IFRAME_READY to use a wildcard target', () => {
    const { parent, channel } = setup();

    channel.post({ type: 'SET_AST', ast: { private: true } });
    expect(parent.postMessage).not.toHaveBeenCalled();

    channel.post({ type: 'IFRAME_READY' });
    channel.post({ type: 'IFRAME_READY', ast: { private: true } });
    expect(parent.postMessage).toHaveBeenCalledTimes(1);
    expect(parent.postMessage).toHaveBeenCalledWith({ type: 'IFRAME_READY' }, '*');
  });

  it('pins the first parent origin and rejects later origin or source changes', () => {
    const { parent, channel, event } = setup();
    const sibling = {} as Window;

    expect(channel.accepts(event(sibling, 'https://attacker.invalid'))).toBe(false);
    expect(channel.accepts(event(parent, 'https://editor.example'))).toBe(true);
    expect(channel.accepts(event(parent, 'https://navigated.example'))).toBe(false);
    expect(channel.accepts(event(sibling, 'https://editor.example'))).toBe(false);
    expect(channel.accepts(event(parent, 'https://editor.example'))).toBe(true);

    channel.post({ type: 'SET_AST', ast: { genuine: true } });
    channel.post({ type: 'url', id: 'vfs-1', path: 'image.png' });
    expect(parent.postMessage).toHaveBeenNthCalledWith(
      1,
      { type: 'SET_AST', ast: { genuine: true } },
      'https://editor.example',
    );
    expect(parent.postMessage).toHaveBeenNthCalledWith(
      2,
      { type: 'url', id: 'vfs-1', path: 'image.png' },
      'https://editor.example',
    );
  });
});
