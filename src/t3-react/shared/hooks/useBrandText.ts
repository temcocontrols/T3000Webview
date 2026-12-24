/**
 * `useBrandText()` — brand a UI label with the running build's name.
 *
 *   const brand = useBrandText();
 *   <span>{brand('T3000 Logs')}</span>          // "T1111 Logs" once the host answered, else unchanged
 */

import { useMemo } from 'react';
import { useAppConfigStore } from '../../store/appConfigStore';
import { brandFromConfig, brandText } from '../brand';

/** Reactive: re-renders the caller when the app config arrives. */
export function useBrandText(): (text?: string | null) => string {
  const config = useAppConfigStore((s) => s.config);
  return useMemo(() => {
    const brand = brandFromConfig(config);
    return (text?: string | null) => (text ? brandText(text, brand) : '');
  }, [config]);
}

/** Same, for code outside a component render (event handlers, error strings). */
export function brandNow(text?: string | null): string {
  return text ? brandText(text, brandFromConfig(useAppConfigStore.getState().config)) : '';
}
