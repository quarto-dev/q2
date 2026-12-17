import { afterEach, describe, expect, it } from 'vitest';
import { selectAllShortcut } from '../../e2e-local-editor/helpers';

const hostPlatform = Object.getOwnPropertyDescriptor(process, 'platform')!;

afterEach(() => {
  Object.defineProperty(process, 'platform', hostPlatform);
});

describe('local-editor keyboard shortcuts', () => {
  it.each(['linux', 'darwin'])('uses the emulated macOS shortcut in WebKit on %s', (platform) => {
    Object.defineProperty(process, 'platform', { value: platform });
    expect(selectAllShortcut('webkit')).toBe('Meta+A');
  });

  it.each(['chromium', 'firefox'])('uses Control+A in %s', (browserName) => {
    expect(selectAllShortcut(browserName)).toBe('Control+A');
  });
});
