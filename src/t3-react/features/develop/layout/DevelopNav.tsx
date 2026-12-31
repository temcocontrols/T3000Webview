/**
 * Develop Navigation
 *
 * Left navigation menu for developer tools
 */

import React from 'react';
import { useNavigate, useLocation } from 'react-router-dom';
import {
  ArrowSyncRegular,
  FolderOpenRegular,
  DatabaseRegular,
  PlugConnectedRegular,
  DocumentBulletListRegular,
  WindowDevToolsRegular,
  ChevronDoubleLeftRegular,
  ChevronDoubleRightRegular,
} from '@fluentui/react-icons';
import styles from './DevelopNav.module.css';

interface NavItem {
  id: string;
  label: string;
  icon: React.ComponentType;
  path: string;
}

/** The developer tools - what the top "Developer" menu used to hold. */
const navItems: NavItem[] = [
  {
    id: 'sync',
    label: 'Sync Configuration',
    icon: ArrowSyncRegular,
    path: '/t3000/develop/sync',
  },
  {
    id: 'files',
    label: 'File Browser',
    icon: FolderOpenRegular,
    path: '/t3000/develop/files',
  },
  {
    id: 'database',
    label: 'Database Viewer',
    icon: DatabaseRegular,
    path: '/t3000/develop/database',
  },
  {
    id: 'transport',
    label: 'Transport Tester',
    icon: PlugConnectedRegular,
    path: '/t3000/develop/transport',
  },
  {
    id: 'logs',
    label: 'T3000 Logs',
    icon: DocumentBulletListRegular,
    path: '/t3000/develop/logs',
  },
  {
    id: 'fluentui-v9',
    label: 'FluentUI v9',
    icon: WindowDevToolsRegular,
    path: '/t3000/develop/fluentui-v9',
  },
];

interface DevelopNavProps {
  isCollapsed: boolean;
  onToggleCollapse: () => void;
}

export const DevelopNav: React.FC<DevelopNavProps> = ({ isCollapsed, onToggleCollapse }) => {
  const navigate = useNavigate();
  const location = useLocation();

  const handleNavClick = (path: string) => {
    navigate(path);
  };

  return (
    <nav className={styles.nav}>
      <div className={styles.header}>
        <h2 className={styles.title}>{!isCollapsed && 'Developer Tools'}</h2>
        <button
          className={styles.collapseButton}
          onClick={onToggleCollapse}
          title={isCollapsed ? 'Expand panel' : 'Collapse panel'}
        >
          {isCollapsed ? <ChevronDoubleRightRegular /> : <ChevronDoubleLeftRegular />}
        </button>
      </div>
      <ul className={styles.navList}>
        {navItems.map((item) => {
          const Icon = item.icon;
          const isActive = location.pathname === item.path;

          return (
            <li key={item.id} className={styles.navItem}>
              <button
                className={`${styles.navButton} ${isActive ? styles.active : ''}`}
                onClick={() => handleNavClick(item.path)}
                title={isCollapsed ? item.label : undefined}
              >
                <span className={styles.iconWrapper}>
                  <Icon />
                </span>
                {!isCollapsed && <span className={styles.label}>{item.label}</span>}
              </button>
            </li>
          );
        })}
      </ul>
    </nav>
  );
};

export default DevelopNav;
