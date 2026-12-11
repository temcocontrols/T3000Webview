/**
 * MobileAppBar — the phone's only top chrome.
 *
 * Two shapes, both from the review artifact:
 *  - `appbar`: back · title + subtitle · bell · theme · kebab (list pages);
 *  - `appbar-unified`: one surface holding the device chip and the three actions
 *    behind a divider (mock home.html).
 */

import React from 'react';
import { MobileIcon } from '../components/MobileIcon/MobileIcon';

export interface MobileAppBarProps {
  title: string;
  subtitle?: string;
  /** Replaces the titles when a page wants the device chip in the bar (mock Home). */
  chip?: React.ReactNode;
  showBack: boolean;
  onBack: () => void;
  alarmCount: number;
  theme: 'light' | 'dark';
  onToggleTheme: () => void;
  onOpenAlarms: () => void;
  onOpenMore: () => void;
}

export const MobileAppBar: React.FC<MobileAppBarProps> = ({
  title,
  subtitle,
  chip,
  showBack,
  onBack,
  alarmCount,
  theme,
  onToggleTheme,
  onOpenAlarms,
  onOpenMore,
}) => {
  const actions = (
    <>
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
