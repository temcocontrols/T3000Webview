/**
 * MobileTheme — the light/dark switch for the phone shell.
 *
 * The desktop app owns the Fluent theme; the phone shell renders its own
 * surfaces from CSS variables (styles/mobile.css), so it carries its own
 * theme and stores it separately. Nothing outside `.t3m` is affected.
 */

import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';

export type MobileTheme = 'light' | 'dark';

const STORAGE_KEY = 't3m.theme';

interface MobileThemeValue {
  theme: MobileTheme;
  setTheme: (theme: MobileTheme) => void;
  toggleTheme: () => void;
}

const MobileThemeContext = createContext<MobileThemeValue>({
  theme: 'light',
  setTheme: () => undefined,
  toggleTheme: () => undefined,
});

const readStoredTheme = (): MobileTheme => {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored === 'light' || stored === 'dark') return stored;
  } catch {
    /* storage can be blocked — fall through to light */
  }
  return 'light';
};

export const MobileThemeProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [theme, setTheme] = useState<MobileTheme>(readStoredTheme);

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_KEY, theme);
    } catch {
      /* ignore */
    }
  }, [theme]);

  const toggleTheme = useCallback(() => {
    setTheme((current) => (current === 'light' ? 'dark' : 'light'));
  }, []);

  const value = useMemo<MobileThemeValue>(
    () => ({ theme, setTheme, toggleTheme }),
    [theme, toggleTheme],
  );

  return <MobileThemeContext.Provider value={value}>{children}</MobileThemeContext.Provider>;
};

export const useMobileTheme = (): MobileThemeValue => useContext(MobileThemeContext);
