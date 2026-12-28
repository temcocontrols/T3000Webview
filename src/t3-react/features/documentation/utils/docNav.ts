/**
 * Documentation navigation helpers.
 *
 * The tree itself is generated from `docs/help/registry.json` by
 * `scripts/docs-registry.mjs` into `docNav.generated.ts`. Two guides exist:
 *
 *   standard/   the user guide
 *   developer/  the developer guide (API, control messages, MCP, archive)
 *
 * `docs/internal/` is not published and never appears here.
 */
import { docNavCounts, docNavSections, type DocGuideId, type DocNavItem, type DocNavSection } from './docNav.generated';

export type { DocGuideId, DocNavItem, DocNavSection };
export { docNavCounts, docNavSections };

export interface DocGuide {
  id: DocGuideId;
  label: string;
  /** the guide landing page (its own index) */
  home: string;
  description: string;
}

export const DOC_GUIDES: DocGuide[] = [
  {
    id: 'standard',
    label: 'Standard Guide',
    home: 'standard/index',
    description: 'Install the program, connect your controllers and work with the screens.',
  },
  {
    id: 'developer',
    label: 'Developer Guide',
    home: 'developer/index',
    description: 'REST API, control messages, MCP server, database and data reference.',
  },
];

/** Which guide a documentation path belongs to. Anything else is the standard guide. */
export function guideOfPath(path: string): DocGuideId {
  return path.startsWith('developer/') ? 'developer' : 'standard';
}

export function guideInfo(guide: DocGuideId): DocGuide {
  return DOC_GUIDES.find((g) => g.id === guide) ?? DOC_GUIDES[0];
}

export function sectionsOfGuide(guide: DocGuideId): DocNavSection[] {
  return docNavSections[guide] ?? [];
}

/** The section + item a path belongs to, if it is in the navigation. */
export function findNavEntry(
  path: string,
): { guide: DocGuideId; section: DocNavSection; item: DocNavItem } | null {
  const guide = guideOfPath(path);
  for (const section of sectionsOfGuide(guide)) {
    const item = section.items.find((i) => i.path === path);
    if (item) return { guide, section, item };
  }
  return null;
}

/** Breadcrumb trail: Documentation › <Guide> › <Section> › <Page>. */
export function getBreadcrumbs(path: string): Array<{ title: string; path?: string }> {
  const guide = guideOfPath(path);
  const info = guideInfo(guide);
  const trail: Array<{ title: string; path?: string }> = [
    { title: 'Documentation', path: '' },
    { title: info.label, path: info.home },
  ];
  const entry = findNavEntry(path);
  if (entry) {
    trail.push({ title: entry.section.title, path: entry.section.items[0]?.path });
    trail.push({ title: entry.item.title });
  } else if (path !== info.home) {
    trail.push({ title: path.split('/').pop() ?? '' });
  }
  return trail;
}
