/**
 * Documentation Content Area
 *
 * Renders one markdown page. There are no per-page User/Developer tabs any more: the guide
 * switch in the sidebar decides which page you are reading (`standard/...` or `developer/...`).
 */
import React, { useMemo, useState } from 'react';
import { Text, Spinner } from '@fluentui/react-components';
import { Marked } from 'marked';
import { useMarkdownContent } from '../hooks/useMarkdownContent';
import { ControlMessagesPage } from './ControlMessagesPage';
import { DeviceSettingsExample } from './DeviceSettingsExample';
import { DOCS_CONFIG } from '@t3-react/config/constants';
import styles from './DocContent.module.css';

interface DocContentProps {
  path: string;
  onNavigate?: (path: string) => void;
}

/** Pages a guide id can point at. */
const CONTROL_MESSAGES_ID = 'developer/building-platform/control-messages/message-index';
const DEVICE_SETTINGS_ID = 'developer/building-platform/device-settings-structure';

/**
 * Resolve a relative markdown link (e.g. "../features/trendlogs.md") against the page it
 * appears in and return the documentation id the viewer routes on.
 *
 * Absolute URLs, mailto:, in-page anchors and root-relative paths are not touched.
 */
function resolveDocPath(currentPath: string, href: string): string | null {
  const target = href.split('#')[0].split('?')[0].trim();
  if (!target) return null;
  if (/^[a-z][a-z0-9+.-]*:/i.test(target)) return null; // http:, https:, mailto:, ...
  if (target.startsWith('/') || target.startsWith('#')) return null;

  // Only markdown pages are routed through the viewer; links to other assets
  // (png, pdf, zip, ...) keep their default browser behaviour.
  const extension = target.match(/\.([a-z0-9]+)$/i);
  if (extension && extension[1].toLowerCase() !== 'md') return null;

  const withoutExt = target.replace(/\.md$/i, '');
  const baseDir = currentPath.split('/').slice(0, -1);
  const parts = [...baseDir, ...withoutExt.split('/')];

  const resolved: string[] = [];
  for (const part of parts) {
    if (!part || part === '.') continue;
    if (part === '..') {
      resolved.pop();
      continue;
    }
    resolved.push(part);
  }

  const docPath = resolved.join('/');
  if (!docPath) return null;
  return docPath.startsWith('standard/') || docPath.startsWith('developer/') ? docPath : `standard/${docPath}`;
}

/** Slug used for heading anchors, so documents can link to a section with "#anchor". */
function slugify(text: string): string {
  return text
    .toLowerCase()
    .trim()
    .replace(/[^\w\s-]/g, '')
    .replace(/\s+/g, '-');
}

/** Give every heading an id so in-page `#anchor` links have something to scroll to. */
function addHeadingAnchors(html: string): string {
  return html.replace(/<h([23])>(.*?)<\/h\1>/gi, (match, level, content) => {
    const text = String(content).replace(/<[^>]+>/g, '');
    const id = slugify(text);
    return id ? `<h${level} id="${id}">${content}</h${level}>` : match;
  });
}

/** External links open in a new tab. */
function externalLinksInNewTab(html: string): string {
  return html.replace(
    /<a\s+href="(https?:\/\/[^"]+)"/gi,
    '<a target="_blank" rel="noopener noreferrer" href="$1"',
  );
}

/** Post-processing applied to every rendered markdown document. */
function processMarkdownHtml(html: string): string {
  return externalLinksInNewTab(addHeadingAnchors(html));
}

export const DocContent: React.FC<DocContentProps> = ({ path, onNavigate }) => {
  const { content, loading, error } = useMarkdownContent(path);
  const [showExample, setShowExample] = useState(false);

  // Markdown is injected as raw HTML, so relative links would otherwise be
  // resolved by the browser against the app URL. Intercept them and route
  // to the matching documentation page instead.
  const handleMarkdownClick = (event: React.MouseEvent<HTMLDivElement>) => {
    if (!onNavigate) return;
    const anchor = (event.target as HTMLElement).closest?.('a');
    if (!anchor) return;

    const href = anchor.getAttribute('href');
    if (!href) return;

    // In-page links ("#some-heading") must be handled here: a raw hash would be
    // interpreted as a route change by the HashRouter and break navigation.
    if (href.startsWith('#')) {
      event.preventDefault();
      const target = document.getElementById(decodeURIComponent(href.slice(1)));
      target?.scrollIntoView({ behavior: 'smooth', block: 'start' });
      return;
    }

    const docPath = resolveDocPath(path, href);
    if (!docPath) return;

    event.preventDefault();
    onNavigate(docPath);
  };

  const html = useMemo(() => {
    if (!content) return '';
    // Standard markdown (and GitHub) treats a single newline as a space, so
    // hard-wrapped source lines reflow into one full-width paragraph.
    const marked = new Marked({ gfm: true, breaks: false });
    return processMarkdownHtml(marked.parse(content) as string);
  }, [content]);

  if (path === CONTROL_MESSAGES_ID && onNavigate) {
    return <ControlMessagesPage onNavigate={onNavigate} />;
  }

  if (loading) {
    return (
      <div className={styles.contentLoading}>
        <div className={styles.loading}>
          <Spinner size="tiny" />
          <Text size={200} weight="regular">
            Loading documentation...
          </Text>
        </div>
      </div>
    );
  }

  if (error) {
    const markdownPath = path.toLowerCase().endsWith('.md') ? path : `${path}.md`;
    return (
      <div className={styles.error}>
        <Text weight="semibold" size={500}>
          Error loading documentation
        </Text>
        <Text size={300}>{error.message}</Text>
        <Text size={200} className={styles.errorHint}>
          Tried local: {DOCS_CONFIG.baseUrl}/{markdownPath}
        </Text>
        <Text size={200} className={styles.errorHint}>
          Tried GitHub fallback: {DOCS_CONFIG.githubRawUrl}/{markdownPath}
        </Text>
        {onNavigate && (
          <button className={styles.docTab} onClick={() => onNavigate('')}>
            <span>Open the documentation home</span>
          </button>
        )}
      </div>
    );
  }

  const canShowExample = path === DEVICE_SETTINGS_ID;

  return (
    <div className={styles.content}>
      {canShowExample && (
        <div className={styles.docTabs}>
          <button
            className={`${styles.docTab} ${!showExample ? styles.docTabActive : ''}`}
            onClick={() => setShowExample(false)}
          >
            <span>Reference</span>
          </button>
          <button
            className={`${styles.docTab} ${showExample ? styles.docTabActive : ''}`}
            onClick={() => setShowExample(true)}
          >
            <span>Example</span>
          </button>
        </div>
      )}
      {showExample && canShowExample ? (
        <DeviceSettingsExample />
      ) : (
        <div
          className={styles.markdown}
          onClick={handleMarkdownClick}
          dangerouslySetInnerHTML={{ __html: html }}
        />
      )}
    </div>
  );
};
