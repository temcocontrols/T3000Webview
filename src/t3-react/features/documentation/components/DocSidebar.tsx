/**
 * Documentation sidebar.
 *
 * A single navigation tree — the sections of the guide you are reading (Standard or
 * Developer), taken from the generated `docNavSections`. No tabs: the guide is switched
 * from the dashboard or from the small link at the bottom of the tree.
 */
import React from 'react';
import { Text } from '@fluentui/react-components';
import {
  AppsListRegular,
  AppFolderRegular,
  ArchiveRegular,
  ArrowRightRegular,
  BookOpenRegular,
  BookRegular,
  ChevronDoubleDownRegular,
  ChevronDoubleUpRegular,
  ChevronDoubleLeftRegular,
  ChevronDoubleRightRegular,
  ChevronDownRegular,
  ChevronRightRegular,
  CodeRegular,
  DataUsageRegular,
  DesktopRegular,
  RocketRegular,
  SettingsRegular,
  SparkleRegular,
} from '@fluentui/react-icons';
import {
  DOC_GUIDES,
  sectionsOfGuide,
  type DocGuideId,
  type DocNavSection,
} from '../utils/docNav';
import { useBrandText } from '@t3-react/shared/hooks/useBrandText';
import styles from './DocSidebar.module.css';

interface DocSidebarProps {
  currentPath: string;
  onNavigate: (path: string) => void;
  expandedSections: Set<string>;
  onToggleSection: (title: string) => void;
  guide: DocGuideId;
  onGuideChange: (guide: DocGuideId) => void;
  isCollapsed?: boolean;
  onToggleCollapse?: () => void;
}

const iconMap: Record<string, React.ReactElement> = {
  Rocket: <RocketRegular />,
  Desktop: <DesktopRegular />,
  DataUsage: <DataUsageRegular />,
  AppsList: <AppsListRegular />,
  Code: <CodeRegular />,
  BookOpen: <BookOpenRegular />,
  Sparkle: <SparkleRegular />,
  Settings: <SettingsRegular />,
  AppFolder: <AppFolderRegular />,
  Archive: <ArchiveRegular />,
};

export const DocSidebar: React.FC<DocSidebarProps> = ({
  currentPath,
  onNavigate,
  expandedSections,
  onToggleSection,
  guide,
  onGuideChange,
  isCollapsed = false,
  onToggleCollapse,
}) => {
  const brand = useBrandText();
  const sections: DocNavSection[] = sectionsOfGuide(guide);
  const otherGuide = DOC_GUIDES.find((g) => g.id !== guide);

  const allExpanded = sections.length > 0 && sections.every((s) => expandedSections.has(s.title));

  const handleExpandCollapseAll = () => {
    if (allExpanded) {
      sections.forEach((s) => onToggleSection(s.title));
    } else {
      sections.forEach((s) => {
        if (!expandedSections.has(s.title)) onToggleSection(s.title);
      });
    }
  };

  return (
    <div className={`${styles.sidebar} ${isCollapsed ? styles.collapsed : ''}`}>
      <div className={styles.header}>
        {!isCollapsed && (
          <Text weight="semibold" size={400}>
            Documentation
          </Text>
        )}
        <div className={styles.headerButtons}>
          {!isCollapsed && (
            <button
              className={styles.expandCollapseButton}
              onClick={handleExpandCollapseAll}
              title={allExpanded ? 'Collapse all sections' : 'Expand all sections'}
            >
              {allExpanded ? <ChevronDoubleUpRegular /> : <ChevronDoubleDownRegular />}
            </button>
          )}
          {onToggleCollapse && (
            <button
              className={styles.collapseButton}
              onClick={onToggleCollapse}
              title={isCollapsed ? 'Expand sidebar' : 'Collapse sidebar'}
            >
              {isCollapsed ? <ChevronDoubleRightRegular /> : <ChevronDoubleLeftRegular />}
            </button>
          )}
        </div>
      </div>

      {!isCollapsed && (
        <nav className={styles.nav}>
          {sections.map((section) => {
            const isExpanded = expandedSections.has(section.title);

            return (
              <div key={section.title} className={styles.section}>
                <button
                  className={styles.sectionHeader}
                  onClick={() => onToggleSection(section.title)}
                >
                  {isExpanded ? (
                    <ChevronDownRegular className={styles.chevron} />
                  ) : (
                    <ChevronRightRegular className={styles.chevron} />
                  )}

                  <span className={styles.sectionIcon}>{iconMap[section.icon] || <BookRegular />}</span>

                  <Text weight="semibold" size={200} className={styles.sectionTitle}>
                    {section.title}
                  </Text>

                  <span className={styles.itemCount}>({section.items.length})</span>
                </button>

                {isExpanded && (
                  <div className={styles.items}>
                    {section.items.map((item) => {
                      const isActive =
                        currentPath === item.path ||
                        currentPath.startsWith(item.path + '/') ||
                        (item.path.includes('control-messages') &&
                          currentPath.includes('control-messages'));

                      return (
                        <button
                          key={item.path}
                          className={`${styles.item} ${isActive ? styles.active : ''}`}
                          onClick={() => onNavigate(item.path)}
                        >
                          <Text size={200}>{brand(item.title)}</Text>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            );
          })}
        </nav>
      )}

      {!isCollapsed && otherGuide && (
        <button
          className={styles.guideSwitch}
          onClick={() => onGuideChange(otherGuide.id)}
          title={otherGuide.description}
        >
          <span className={styles.guideSwitchLabel}>
            {otherGuide.id === 'developer' ? (
              <CodeRegular className={styles.guideSwitchIcon} />
            ) : (
              <BookRegular className={styles.guideSwitchIcon} />
            )}
            <span>{otherGuide.label}</span>
          </span>
          <ArrowRightRegular className={styles.guideSwitchArrow} />
        </button>
      )}
    </div>
  );
};
