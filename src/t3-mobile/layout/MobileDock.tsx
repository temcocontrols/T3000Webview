/**
 * MobileDock - the five bottom tabs.
 *
 * Home / Inputs / Outputs / Variables / More. The tabs are routes, not drawers:
 * every destination is a real page with its own app-bar title.
 */

import React from 'react';
import { Link, useLocation } from 'react-router-dom';
import { MobileIcon, type MobileIconName } from '../components/MobileIcon/MobileIcon';

interface DockTab {
  id: string;
  label: string;
  to: string;
  icon: MobileIconName;
}

export const DOCK_TABS: DockTab[] = [
  { id: 'home', label: 'Home', to: '/t3000', icon: 'home' },
  { id: 'inputs', label: 'Inputs', to: '/t3000/inputs', icon: 'inputs' },
  { id: 'outputs', label: 'Outputs', to: '/t3000/outputs', icon: 'outputs' },
  { id: 'variables', label: 'Variables', to: '/t3000/variables', icon: 'variables' },
  { id: 'more', label: 'More', to: '/t3000/more', icon: 'more' },
];

/** A tab stays lit on everything below it: /t3000/inputs stays lit on /t3000/inputs/3/range. */
const isActive = (pathname: string, to: string): boolean => {
  if (to === '/t3000') return pathname === to || pathname === '/t3000/dashboard';
  return pathname === to || pathname.startsWith(`${to}/`);
};

export interface MobileDockProps {
  alarmCount: number;
}

export const MobileDock: React.FC<MobileDockProps> = ({ alarmCount }) => {
  const { pathname } = useLocation();
  // `/t3000/` and `/t3000` are the same tab root.
  const path = pathname.replace(/\/+$/, '') || '/';

  return (
    <nav className="tabbar" aria-label="Primary">
      {DOCK_TABS.map((tab) => {
        const active = isActive(path, tab.to);
        return (
          <Link
            key={tab.id}
            className="tab"
            to={tab.to}
            aria-selected={active}
            aria-current={active ? 'page' : undefined}
          >
            <MobileIcon name={tab.icon} size={20} />
            {tab.label}
            {tab.id === 'more' && alarmCount > 0 ? <span className="badge">{alarmCount > 99 ? '99+' : alarmCount}</span> : null}
          </Link>
        );
      })}
    </nav>
  );
};
