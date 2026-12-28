/**
 * Documentation Page
 *
 * Layout: sidebar (guide switch + generated navigation), breadcrumb, content.
 * The guide landing page (`<guide>/index`) shows the dashboard; every other page shows markdown.
 */
import React, { useState } from 'react';
import { DocSidebar, DocContent, DocBreadcrumb, DocHome } from '../components';
import { useDocNavigation } from '../hooks/useDocNavigation';
import styles from './DocumentationPage.module.css';

export const DocumentationPage: React.FC = () => {
  const [isCollapsed, setIsCollapsed] = useState(false);
  const { currentPath, guide, guideInfo, expandedSections, navigateToDoc, switchGuide, toggleSection } =
    useDocNavigation();

  const isGuideHome = currentPath === guideInfo.home;

  return (
    <div className={styles.container}>
      <DocSidebar
        currentPath={currentPath}
        onNavigate={navigateToDoc}
        expandedSections={expandedSections}
        onToggleSection={toggleSection}
        guide={guide}
        onGuideChange={switchGuide}
        isCollapsed={isCollapsed}
        onToggleCollapse={() => setIsCollapsed(!isCollapsed)}
      />

      <div className={styles.main}>
        <DocBreadcrumb currentPath={currentPath} onNavigate={navigateToDoc} />
        {isGuideHome ? (
          <DocHome
            guide={guide}
            onNavigate={navigateToDoc}
            onGuideChange={switchGuide}
          />
        ) : (
          <DocContent path={currentPath} onNavigate={navigateToDoc} />
        )}
      </div>
    </div>
  );
};
