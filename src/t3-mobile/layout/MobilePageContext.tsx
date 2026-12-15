/**
 * MobilePageContext — lets a page describe its app bar without wrapping itself
 * in a layout component.
 *
 * Usage in a page:   useMobilePage({ title: 'Inputs', subtitle: '48 points' })
 * Usage in shell:    const { title, subtitle, backTo } = useMobilePageMeta()
 */

import React, { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';

export interface MobilePageMeta {
  title: string;
  /** Second line of the app bar. */
  subtitle?: string;
  /** Set on pages below the tabs; the tab roots omit it and get no back arrow. */
  backTo?: string;
  /** Show the device chip under the app bar (the mock does this on Home only). */
  deviceChip?: boolean;
  onRefresh?: () => void;
}

interface MobilePageContextValue {
  meta: MobilePageMeta;
  setMeta: (meta: MobilePageMeta) => void;
}

const DEFAULT_META: MobilePageMeta = { title: 'T3000' };

const MobilePageContext = createContext<MobilePageContextValue>({
  meta: DEFAULT_META,
  setMeta: () => undefined,
});

export const MobilePageProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [meta, setMetaState] = useState<MobilePageMeta>(DEFAULT_META);
  const setMeta = useCallback((next: MobilePageMeta) => setMetaState(next), []);

  return (
    <MobilePageContext.Provider value={{ meta, setMeta }}>
      {children}
    </MobilePageContext.Provider>
  );
};

/** Shell reads this to drive the app bar. */
export const useMobilePageMeta = (): MobilePageMeta => useContext(MobilePageContext).meta;

/** Pages call this to register their app bar. */
export const useMobilePage = (meta: MobilePageMeta): void => {
  const { setMeta } = useContext(MobilePageContext);

  // Keep the latest refresh handler in a ref so the effect only re-runs when the
  // visible strings change — a page that recreates its callback on every render
  // must not push a new meta object into the shell each time.
  const onRefreshRef = useRef(meta.onRefresh);
  useEffect(() => {
    onRefreshRef.current = meta.onRefresh;
  });

  const { title, subtitle, backTo, deviceChip } = meta;

  useEffect(() => {
    // The wrapper always delegates to the latest ref, so refresh never needs to
    // be an effect dependency — pages recreate their callbacks every render.
    setMeta({
      title,
      subtitle,
      backTo,
      deviceChip,
      onRefresh: () => onRefreshRef.current?.(),
    });
    return () => setMeta(DEFAULT_META);
  }, [title, subtitle, backTo, deviceChip, setMeta]);
};
