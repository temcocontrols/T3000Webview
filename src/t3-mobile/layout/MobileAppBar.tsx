/**
 * MobileAppBar — the phone's only top chrome.
 *
 * Two shapes, both from the review artifact:
 *  - `appbar`: back · title + subtitle · [refresh] · bell · theme · kebab (list pages);
 *  - `appbar-unified`: one surface holding the device chip and the actions behind
 *    a divider (mock home.html).
 *
 * The refresh action only appears when the page registered `onRefresh` through
 * useMobilePage, so it is the same read-from-device handler the page already uses.
 */

import React, { useCallback, useState } from 'react';
import { MobileIcon } from '../components/MobileIcon/MobileIcon';

export interface MobileAppBarProps {
  title: string;
  subtitle?: string;
  /** Replaces the titles when a page wants the device chip in the bar (mock Home). */
  chip?: React.ReactNode;
  showBack: boolean;
  onBack: () => void;
  /** Registered by the page; when present the bar shows the refresh action. */
  onRefresh?: () => void;
  alarmCount: number;
  theme: 'light' | 'dark';
  onToggleTheme: () => void;
  onOpenAlarms: () => void;
  onOpenMore: () => void;
}

/** Keep the spinner on screen long enough to read, even when the read is instant. */
const SPIN_MIN_MS = 400;

export const MobileAppBar: React.FC<MobileAppBarProps> = ({
  title,
  subtitle,
  chip,
  showBack,
  onBack,
  onRefresh,
  alarmCount,
  theme,
  onToggleTheme,
  onOpenAlarms,
  onOpenMore,
}) => {
  const [refreshing, setRefreshing] = useState(false);

  const handleRefresh = useCallback(async () => {
    if (!onRefresh) return;
    setRefreshing(true);
    const started = Date.now();
    try {
      await Promise.resolve(onRefresh());
      const elapsed = Date.now() - started;
      if (elapsed < SPIN_MIN_MS) {
        await new Promise((resolve) => setTimeout(resolve, SPIN_MIN_MS - elapsed));
      }
    } finally {
      setRefreshing(false);
    }
  }, [onRefresh]);

  const actions = (
    <>
      {onRefresh ? (
        <button
          type="button"
          className={refreshing ? 'icon-btn is-busy' : 'icon-btn'}
          onClick={() => void handleRefresh()}
          disabled={refreshing}
          aria-label="Refresh from device"
          title="Refresh from device"
        >
          <MobileIcon name="refresh" size={18} />
        </button>
      ) : null}

      <button
        type="button"
        className="icon-btn"
        onClick={onOpenAlarms}
        aria-label={alarmCount ? `Alarms, ${alarmCount} unacknowledged` : 'Alarms'}
      >
        <MobileIcon name="bell" size={18} />
        {alarmCount > 0 && <span className="badge">{alarmCount > 99 ? '99+' : alarmCount}</span>}
      </button>

      <button
        type="button"
        className="icon-btn"
        onClick={onToggleTheme}
        aria-label={theme === 'dark' ? 'Switch to light theme' : 'Switch to dark theme'}
      >
        <MobileIcon name={theme === 'dark' ? 'sun' : 'moon'} size={18} />
      </button>

      <button type="button" className="icon-btn" onClick={onOpenMore} aria-label="More pages">
        <MobileIcon name="kebab" size={18} />
      </button>
    </>
  );

  if (chip) {
    return (
      <header className="appbar appbar-unified">
        {chip}
        <div className="appbar-actions">{actions}</div>
      </header>
    );
  }

  return (
    <header className="appbar">
      {showBack && (
        <button type="button" className="icon-btn" onClick={onBack} aria-label="Back">
          <MobileIcon name="back" size={18} />
        </button>
      )}

      <div className="titles">
        <b>{title}</b>
        {subtitle ? <span>{subtitle}</span> : null}
      </div>

      {actions}
    </header>
  );
};
