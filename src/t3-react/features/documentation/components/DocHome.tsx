/**
 * Documentation dashboard (`/t3000/documentation`).
 *
 * A short summary of what the documentation holds, then both guides with their sections.
 * Next to each guide name sits the link into that guide.
 */
import React from 'react';
import { Text } from '@fluentui/react-components';
import { ArrowRightRegular, BookRegular, CodeRegular } from '@fluentui/react-icons';
import {
  DOC_GUIDES,
  docNavCounts,
  sectionsOfGuide,
  type DocGuideId,
} from '../utils/docNav';
import styles from './DocHome.module.css';

interface DocHomeProps {
  guide: DocGuideId;
  onNavigate: (path: string) => void;
  onGuideChange: (guide: DocGuideId) => void;
}

const pagesLabel = (n: number) => `${n} ${n === 1 ? 'page' : 'pages'}`;

export const DocHome: React.FC<DocHomeProps> = ({ onNavigate, onGuideChange }) => (
  <div className={styles.home}>
    <Text as="h1" weight="semibold" size={700} className={styles.title}>
      Documentation
    </Text>

    <Text size={300} className={styles.summary}>
      The documentation comes in two guides. The Standard Guide explains how to install the program,
      connect the controllers and work with the screens. The Developer Guide describes the REST API,
      the control messages, the MCP server and the data reference.
    </Text>

    {DOC_GUIDES.map((g) => (
      <section key={g.id} className={styles.guide}>
        <div className={styles.guideHead}>
          <Text as="h2" weight="semibold" size={500} className={styles.guideTitle}>
            {g.label}
          </Text>
          <span className={styles.guideCount}>{pagesLabel(docNavCounts[g.id])}</span>
          <button
            className={styles.switch}
            onClick={() => onGuideChange(g.id)}
            title={g.description}
          >
            {g.id === 'developer' ? (
              <CodeRegular className={styles.switchIcon} />
            ) : (
              <BookRegular className={styles.switchIcon} />
            )}
            <span>More</span>
            <ArrowRightRegular className={styles.switchArrow} />
          </button>
        </div>
        <Text size={300} className={styles.guideText}>
          {g.description}
        </Text>

        <div className={styles.sections}>
          {sectionsOfGuide(g.id).map((section) => (
            <button
              key={section.title}
              className={styles.section}
              onClick={() => onNavigate(section.items[0]?.path ?? g.home)}
            >
              <span className={styles.sectionName}>{section.title}</span>
              <span className={styles.sectionCount}>{section.items.length}</span>
              <ArrowRightRegular className={styles.sectionArrow} />
            </button>
          ))}
        </div>
      </section>
    ))}
  </div>
);
