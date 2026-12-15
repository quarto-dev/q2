import { useState, useCallback, useEffect, useMemo, type ReactNode } from 'react';
import type { ColorScheme } from '../services/preferences';
import { getPreference, setPreference } from '../services/preferences';
import { ThemeContext, type EffectiveTheme } from './themeContext';

const DARK_MEDIA_QUERY = '(prefers-color-scheme: dark)';
const CYCLE_ORDER: ColorScheme[] = ['auto', 'dark', 'light'];

function getSystemTheme(): EffectiveTheme {
  return window.matchMedia(DARK_MEDIA_QUERY).matches ? 'dark' : 'light';
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [colorScheme, setColorSchemeState] = useState<ColorScheme>(
    () => getPreference('colorScheme'),
  );
  const [systemTheme, setSystemTheme] = useState<EffectiveTheme>(getSystemTheme);

  useEffect(() => {
    const mql = window.matchMedia(DARK_MEDIA_QUERY);
    const handler = (event: MediaQueryListEvent) => {
      setSystemTheme(event.matches ? 'dark' : 'light');
    };
    mql.addEventListener('change', handler);
    return () => mql.removeEventListener('change', handler);
  }, []);

  const effectiveTheme: EffectiveTheme = colorScheme === 'auto' ? systemTheme : colorScheme;

  useEffect(() => {
    const root = document.documentElement;
    root.classList.remove('dark', 'light');
    root.classList.add(effectiveTheme);
  }, [effectiveTheme]);

  const setColorScheme = useCallback((scheme: ColorScheme) => {
    setPreference('colorScheme', scheme);
    setColorSchemeState(scheme);
  }, []);

  const cycleColorScheme = useCallback(() => {
    setColorSchemeState((current) => {
      const index = CYCLE_ORDER.indexOf(current);
      const next = CYCLE_ORDER[(index + 1) % CYCLE_ORDER.length];
      setPreference('colorScheme', next);
      return next;
    });
  }, []);

  const value = useMemo(() => ({
    colorScheme,
    setColorScheme,
    cycleColorScheme,
    effectiveTheme,
  }), [colorScheme, setColorScheme, cycleColorScheme, effectiveTheme]);

  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}
