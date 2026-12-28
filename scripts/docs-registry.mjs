#!/usr/bin/env node
/**
 * docs-registry.mjs - the registry is the single source of structure.
 *
 *   node scripts/docs-registry.mjs --seed    merge the file tree into docs/help/registry.json
 *                                            (existing entries win; new pages get defaults)
 *   node scripts/docs-registry.mjs           generate everything derived from the registry:
 *                                            docs/docfx.json, per-folder toc.yml,
 *                                            docs/help/index.json, docs/help/page-meta.json
 *   node scripts/docs-registry.mjs --check   same, but only report drift (exit 1) and run the
 *                                            CHM-manifest parity check
 */
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';

const ROOT = process.cwd();
const DOCS = path.join(ROOT, 'docs');
const REGISTRY_FILE = path.join(DOCS, 'help', 'registry.json');
// This repository publishes two guides: 'standard' (end users) and 'developer' (integrators).
// docs/internal holds working notes and is never published.
const AREAS = ['standard', 'developer'];
const AUDIENCE = { standard: 'user', developer: 'developer' };
const NOINDEX_AREAS = [];   // areas kept out of search; add one here rather than editing docfx.json
const SKIP_DIRS = new Set(['media', 'images', 'uploads', 'img', 'node_modules', '.git']);
const CHM_MANIFESTS = ['manual.json', 'reference.json', 'engineering.json'];

const args = process.argv.slice(2);
const doSeed = args.includes('--seed');
const doCheck = args.includes('--check');

// ---------------------------------------------------------------- helpers
const rel = (p) => path.relative(ROOT, p).split(path.sep).join('/');

function walkMd(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    if (e.name.startsWith('.')) continue;
    const p = path.join(dir, e.name);
    if (e.isDirectory()) {
      if (SKIP_DIRS.has(e.name)) continue;
      walkMd(p, out);
    } else if (e.name.toLowerCase().endsWith('.md')) {
      out.push(p);
    }
  }
  return out;
}

function firstH1(text) {
  for (const line of text.split(/\r?\n/)) {
    const m = /^#\s+(.+?)\s*$/.exec(line);
    if (m) return m[1].replace(/[*_`]/g, '').trim();
  }
  return null;
}

function headings(text) {
  const out = [];
  for (const line of text.split(/\r?\n/)) {
    const m = /^#{2,3}\s+(.+?)\s*$/.exec(line);
    if (m) out.push(m[1].replace(/[*_`]/g, '').trim());
  }
  return out;
}

function prettify(name) {
  return name
    .replace(/\.md$/i, '')
    .replace(/^\d+[\s._-]*/, '')
    .replace(/[-_]+/g, ' ')
    .replace(/\b\w/g, (c) => c.toUpperCase())
    .trim();
}

function gitInfo(relPath) {
  try {
    const out = execFileSync('git', ['log', '-1', '--format=%an|%h|%ad', '--date=short', '--', relPath], {
      cwd: ROOT,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim();
    if (!out) return null;
    const [author, sha, date] = out.split('|');
    return { author, sha, date };
  } catch {
    return null;
  }
}

// ---------------------------------------------------------------- registry
function loadRegistry() {
  if (!fs.existsSync(REGISTRY_FILE)) return { version: 1, areas: {}, pages: {}, waivers: {} };
  return JSON.parse(fs.readFileSync(REGISTRY_FILE, 'utf8'));
}

/** Build the page map the tree implies, merged with whatever the registry already says. */
function buildPages(existing) {
  const pages = {};
  for (const area of AREAS) {
    const areaDir = path.join(DOCS, area);
    if (!fs.existsSync(areaDir)) continue;
    for (const file of walkMd(areaDir)) {
      const relDoc = rel(file);                        // docs/standard/screens/x.md
      const id = relDoc.replace(/^docs\//, '').replace(/\.md$/i, '');
      const parts = id.split('/');                     // [area, chapter?, ...]
      const chapter = parts.length > 2 ? parts[1] : '(root)';
      const text = fs.readFileSync(file, 'utf8');
      const prev = existing[id] ?? {};
      pages[id] = {
        title: prev.title ?? firstH1(text) ?? prettify(path.basename(file)),
        area,
        chapter: prev.chapter ?? chapter,
        order: prev.order ?? 0,
        audience: prev.audience ?? AUDIENCE[area] ?? 'contributing',
        ship: prev.ship ?? true,
        owner: prev.owner ?? 'docs',
        tags: prev.tags ?? [],
        keywords: prev.keywords ?? [],
        help_ids: prev.help_ids ?? [],
        code: prev.code ?? [],
        reviewed: prev.reviewed ?? null,
      };
    }
  }
  // order: keep curated values, otherwise 10,20,30... inside each chapter
  const byChapter = new Map();
  for (const id of Object.keys(pages).sort()) {
    const key = `${pages[id].area}/${pages[id].chapter}`;
    if (!byChapter.has(key)) byChapter.set(key, []);
    byChapter.get(key).push(id);
  }
  for (const ids of byChapter.values()) {
    let n = 0;
    for (const id of ids) {
      n += 10;
      const curated = existing[id]?.order;
      if (curated === undefined) pages[id].order = n;
      else pages[id].order = curated;
    }
  }
  // an explicit per-chapter list (CHAPTER_ITEM_ORDER) beats both of the above
  applyChapterItemOrder(pages);
  return pages;
}

// ---------------------------------------------------------------- generators
function genDocfxJson() {
  const content = [{ files: ['index.md', 'toc.yml'] }];
  // asset folders are not page folders: keep the built site identical to the registry
  const assetExclude = ['**/images/**', '**/media/**', '**/uploads/**', '**/img/**'];
  for (const area of AREAS) content.push({ files: [`${area}/**/*.{md,yml}`], src: '.', dest: '.', exclude: assetExclude });
  content.push({ files: ['admin/**/*.md'], src: '.', dest: '.', exclude: assetExclude });
  const noindex = {};
  for (const a of NOINDEX_AREAS) noindex[`${a}/**`] = true;
  noindex['admin/**'] = true;
  return {
    build: {
      content,
      resource: [
        { files: ['**/*.{png,jpg,jpeg,gif,svg,webp,ico}', '**/*.pdf', '**/*.zip'], exclude: ['todo/**'] },
        // runtime data the template layer reads (page-meta bar); tooling reads index.json
        { files: ['help/index.json', 'help/page-meta.json'] },
      ],
      dest: '../dist/docs',
      template: ['default', 'modern', 'templates/t3000'],
      globalMetadata: {
        _appName: 'T3000',
        _appTitle: 'T3000 Documentation',
        _appFooter: 'T3 Controls - T3000 documentation',
        _enableSearch: true,
        _lang: 'en',
      },
      fileMetadata: { _noindex: noindex },
      disableGitFeatures: false,
    },
  };
}

function genNavbar() {
  const lines = [
    '# Documentation - top navigation bar (generated by scripts/docs-registry.mjs)',
    'items:',
    '- { name: Home, href: index.md }',
    '- name: Standard Guide',
    '  href: standard/',
    '- name: Developer Guide',
    '  href: developer/',
  ];
  return lines.join('\n') + '\n';
}

/** toc.yml for every folder that holds pages: files first (registry order), then child folders. */
function genTocs(pages) {
  const files = new Map();      // folder -> [pageId]
  const childDirs = new Map();  // folder -> Set(childFolder)
  for (const [id, p] of Object.entries(pages)) {
    const folder = path.posix.dirname(id);           // t3000/features
    if (!files.has(folder)) files.set(folder, []);
    files.get(folder).push(id);
    const parents = folder.split('/');
    for (let i = 1; i < parents.length; i++) {
      const parent = parents.slice(0, i).join('/');
      const child = parents.slice(0, i + 1).join('/');
      if (!childDirs.has(parent)) childDirs.set(parent, new Set());
      childDirs.get(parent).add(child);
    }
  }

  const out = new Map(); // docs-relative toc path -> content
  for (const [folder, ids] of files) {
    const lines = [`# generated by scripts/docs-registry.mjs - do not edit`, 'items:'];
    for (const id of ids.sort((a, b) => pages[a].order - pages[b].order || a.localeCompare(b))) {
      lines.push(`- name: ${JSON.stringify(pages[id].title)}`);
      lines.push(`  href: ${path.posix.basename(id)}.md`);
    }
    for (const child of [...(childDirs.get(folder) ?? [])].sort()) {
      lines.push(`- name: ${JSON.stringify(prettify(path.posix.basename(child)))}`);
      lines.push(`  href: ${path.posix.basename(child)}/toc.yml`);
    }
    out.set(`${folder}/toc.yml`, lines.join('\n') + '\n');
  }
  return out;
}

function genIndexJson(pages) {
  const list = Object.keys(pages).sort().map((id) => {
    const p = pages[id];
    const file = path.join(DOCS, `${id}.md`);
    const text = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
    return {
      id,
      url: `/docs/${id}.html`,
      title: p.title,
      area: p.area,
      chapter: p.chapter,
      order: p.order,
      audience: p.audience,
      ship: p.ship,
      owner: p.owner,
      tags: p.tags,
      keywords: p.keywords,
      git: gitInfo(rel(file)),
      reviewed: p.reviewed,
      stale: false,
      headings: headings(text),
      code: p.code,
    };
  });
  return {
    generated: new Date().toISOString().slice(0, 10),
    pages: list,
    counts: { total: list.length, ship: list.filter((p) => p.ship).length },
  };
}

function genPageMeta(index) {
  const meta = {};
  for (const p of index.pages) {
    meta[p.id] = { updated: p.git?.date ?? null, sha: p.git?.sha ?? null, owner: p.owner, stale: p.stale, t: p.title };
  }
  return meta;
}

// ---------------------------------------------------------------- app navigation
// The sidebar of the in-app documentation is generated, not hand-written: one tree per guide,
// sections = chapters, items = pages.
const CHAPTER_TITLES = {
  'getting-started': 'Getting Started',
  devices: 'Devices',
  'data-points': 'Data Points',
  screens: 'Screens',
  displays: 'Displays',
  'shared-database': 'Shared Database',
  guides: 'Guides',
  releases: 'Releases',
  'quick-start': 'Quick Start',
  'api-reference': 'API Reference',
  'building-platform': 'Building Platform',
  'control-messages': 'Control Messages',
  actions: 'Actions',
  'design-studio-api': 'Design Studio API',
  mcp: 'MCP',
  'tstat-lcd': 'Tstat LCD',
  bacnet: 'BACnet',
  architecture: 'Architecture',
  components: 'Components',
  'design-hub': 'Design Hub',
  archive: 'Archive',
};
const CHAPTER_ORDER = {
  standard: ['getting-started', 'devices', 'data-points', 'screens', 'displays', 'shared-database', 'guides', 'releases'],
  developer: ['quick-start', 'api-reference', 'building-platform', 'control-messages', 'actions',
    'design-studio-api', 'mcp', 'devices', 'architecture', 'design-hub', 'guides', 'archive'],
};
const CHAPTER_ICONS = {
  'getting-started': 'Rocket',
  devices: 'Desktop',
  'data-points': 'DataUsage',
  screens: 'AppsList',
  displays: 'AppsList',
  'shared-database': 'DataUsage',
  guides: 'BookOpen',
  releases: 'BookOpen',
  'quick-start': 'Rocket',
  'api-reference': 'Code',
  'building-platform': 'Settings',
  'control-messages': 'Code',
  actions: 'Code',
  'design-studio-api': 'Code',
  mcp: 'Sparkle',
  'tstat-lcd': 'AppsList',
  bacnet: 'DataUsage',
  architecture: 'AppFolder',
  components: 'AppsList',
  'design-hub': 'AppsList',
  archive: 'Archive',
};

// Explicit item order per chapter. Keys are `area/chapter`, values are the page ids without
// that prefix. Listed pages come first in exactly this order; anything left over keeps the
// registry order and then sorts alphabetically. This is the single place where a chapter's
// reading order is decided - the scattered registry `order` numbers no longer drift it.
const CHAPTER_ITEM_ORDER = {
  'standard/getting-started': ['overview', 'installation', 'configuration'],
  'standard/devices': ['connecting-devices', 'configuration', 'monitoring', 'troubleshooting'],
  'standard/data-points': ['inputs', 'outputs', 'variables', 'programs', 'pid-loops'],
  // matches the app toolbar: Graphics, Schedules, Holidays, Trend Logs, Alarms
  'standard/screens': ['graphics', 'schedules', 'holidays', 'trendlogs', 'alarms'],
  'standard/displays': [
    'tstat-lcd/index', 'tstat-lcd/system-overview', 'tstat-lcd/edit-mode', 'tstat-lcd/widget-types',
    'eez-studio/01-overview', 'eez-studio/02-creating-projects', 'eez-studio/03-editing-screens',
    'eez-studio/04-eez-flow', 'eez-studio/05-preview-and-deploy', 'eez-studio/06-reference-and-faq',
  ],
  'standard/shared-database': ['overview', 'sql-server-setup', 'center-db-configuration'],
  'standard/guides': ['best-practices', 'performance-tuning', 'faq', 'troubleshooting'],
  'standard/releases': ['beta-web-ui-announcement', 'changelog/2026-10-11'],
  'developer/quick-start': ['overview', 'installation', 'configuration'],
  'developer/api-reference': ['overview', 'control-automation', 'data-points', 'rest-api',
    'database-management', 'websocket-api', 'device-management', 'developer-tools', 'events',
    'generic-tables', 'modbus-protocol', 'system-utilities', 'trendlogs'],
  'developer/building-platform': ['overview', 'bacnet-commands', 'bacnet-protocol',
    'data-structures', 'device-settings-structure', 'settings-field-mapping'],
  'developer/control-messages': ['message-index', 'message-5-get-panel-range-info',
    'message-8-open-entry-edit-window', 'message-9-save-image', 'message-10-save-library-data',
    'message-11-delete-image', 'message-12-get-selected-device-info', 'message-13-bind-device',
    'message-14-save-new-library-data', 'message-15-logging-data', 'message-17',
    'message-23-app-config', 'message-get-entries', 'message-get-initial-data',
    'message-get-panel-data', 'message-get-panels-list', 'message-save-graphic-data',
    'message-update-entry', 'message-update-webview-list'],
  'developer/actions': ['action-17-refresh', 'action-3-vs-16', 'action-3-limitations',
    'point-update-apis', 'point-update-summary', 'action-16-field-mapping'],
  'developer/design-studio-api': ['index', 'endpoints', 'screen-json', 'json-schema'],
  'developer/mcp': ['index', 'api-examples', 'claude-desktop', 'vscode-copilot'],
  'developer/devices': ['configuration', 'lan-scanner', 'ffi-device-tree'],
  'developer/architecture': ['system-overview', 'device-loading', 'shared-database', 'status-bar'],
  'developer/guides': ['best-practices', 'performance-tuning', 'faq', 'troubleshooting'],
};

// Sub-folder of docs/<area>/archive -> label in the sidebar ("Archive · <label>").
const ARCHIVE_SUBTITLES = {
  code: 'Code',
  development: 'Development',
  implementations: 'Implementations',
  revnotes: 'Release Notes',
};

function applyChapterItemOrder(pages) {
  for (const [key, suffixes] of Object.entries(CHAPTER_ITEM_ORDER)) {
    suffixes.forEach((suffix, i) => {
      const id = `${key}/${suffix}`;
      if (pages[id]) pages[id].order = (i + 1) * 10;
    });
  }
}

function genAppNav(pages) {
  const sections = { standard: [], developer: [] };
  for (const area of AREAS) {
    const byKey = new Map();
    for (const [id, p] of Object.entries(pages)) {
      if (p.area !== area) continue;
      if (p.chapter === '(root)') continue; // the guide landing page is not a nav entry
      let key = p.chapter;
      let title = CHAPTER_TITLES[p.chapter] ?? prettify(p.chapter);
      if (p.chapter === 'archive') {
        const sub = id.split('/')[2] ?? 'other';
        key = `archive/${sub}`;
        title = `Archive \u00b7 ${ARCHIVE_SUBTITLES[sub] ?? prettify(sub)}`;
      }
      if (!byKey.has(key)) byKey.set(key, { title, items: [] });
      byKey.get(key).items.push({ id, title: p.title, order: p.order });
    }
    const list = CHAPTER_ORDER[area] ?? [];
    const ordered = [...byKey.entries()].sort((a, b) => {
      const ia = list.indexOf(a[0].split('/')[0]);
      const ib = list.indexOf(b[0].split('/')[0]);
      return (ia === -1 ? 999 : ia) - (ib === -1 ? 999 : ib) || a[0].localeCompare(b[0]);
    });
    for (const [key, s] of ordered) {
      s.items.sort((x, y) => x.order - y.order || x.id.localeCompare(y.id));
      sections[area].push({
        title: s.title,
        icon: CHAPTER_ICONS[key.split('/')[0]] ?? 'BookOpen',
        items: s.items.map(({ id, title }) => ({ title, path: id })),
      });
    }
  }
  const counts = Object.fromEntries(AREAS.map((a) => [a, Object.keys(pages).filter((id) => pages[id].area === a && pages[id].chapter !== '(root)').length]));
  return [
    '// generated by scripts/docs-registry.mjs - do not edit',
    '// The documentation sidebar: one tree per guide, sections = chapters, items = pages.',
    '',
    'export interface DocNavItem {',
    '  title: string;',
    '  path: string;',
    '}',
    '',
    'export interface DocNavSection {',
    '  title: string;',
    '  icon: string;',
    '  items: DocNavItem[];',
    '}',
    '',
    "export type DocGuideId = 'standard' | 'developer';",
    '',
    'export const docNavCounts: Record<DocGuideId, number> = ' + JSON.stringify(counts) + ';',
    '',
    'export const docNavSections: Record<DocGuideId, DocNavSection[]> = ' + JSON.stringify(sections, null, 2) + ';',
    '',
  ].join('\n');
}

// ---------------------------------------------------------------- CHM parity
function chmParity(pages) {
  const problems = [];
  const claimed = new Set();
  for (const name of CHM_MANIFESTS) {
    const file = path.join(DOCS, 'help', name);
    if (!fs.existsSync(file)) continue;
    const man = JSON.parse(fs.readFileSync(file, 'utf8'));
    for (const ch of man.chapters ?? []) {
      const froms = Array.isArray(ch.from) ? ch.from : [ch.from];
      for (const from of froms) {
        const dir = path.join(DOCS, from);
        if (!fs.existsSync(dir)) { problems.push(`${name}: chapter "${ch.title}" points at missing folder ${from}`); continue; }
        for (const f of walkMd(dir)) {
          const id = rel(f).replace(/^docs\//, '').replace(/\.md$/i, '');
          claimed.add(id);
          if (!pages[id]) problems.push(`${name}: "${id}" is in the CHM but not in the registry`);
        }
      }
    }
  }
  const shippedNotClaimed = Object.entries(pages).filter(([id, p]) => p.ship && !claimed.has(id)).map(([id]) => id);
  return { problems, claimed: claimed.size, shippedNotClaimed };
}

/** The authoring dashboard, rendered as a normal page at /docs/admin/ (noindex). */
function genDashboard(pages, index, parity) {
  const byChapter = new Map();
  for (const p of index.pages) {
    const key = `${p.area}/${p.chapter}`;
    byChapter.set(key, (byChapter.get(key) ?? 0) + 1);
  }
  const unowned = index.pages.filter((p) => p.owner === 'docs').length;
  const rows = [...byChapter.entries()]
    .sort()
    .map(([k, n]) => `| ${k} | ${n} |`)
    .join('\n');

  return `# Documentation dashboard

> Generated by \`scripts/docs-registry.mjs\` on ${index.generated}. Do not edit by hand.

| Metric | Value |
|---|---|
| pages | ${index.pages.length} |
| shipped in the CHM | ${index.counts.ship} |
| claimed by a CHM manifest | ${parity.claimed} |
| owned by a real owner | ${index.pages.length - unowned} |
| still on the placeholder owner (\`docs\`) | ${unowned} |
| pages with \`code\` ownership globs | ${index.pages.filter((p) => p.code.length).length} |
| CHM parity problems | ${parity.problems.length} |

## Pages per area / chapter

| area / chapter | pages |
|---|---|
${rows}

## What the numbers mean

- **owned by a real owner** - \`owner: \"docs\"\` is the seed value; replace it with the team or role
  that owns the page (\`trendlog\`, \`bacnet\`, \`ui\`, ...). Unowned pages are the ones that go stale first.
- **pages with \`code\` globs** - a page that claims code can be marked stale automatically and can fail
  the \`docs-owed\` gate. Today none do.
- **CHM parity problems** - a page referenced by the shipped help file that the site cannot serve.
`;
}

// ---------------------------------------------------------------- main
function main() {
  const existing = loadRegistry();
  const pages = buildPages(existing.pages ?? {});
  const parity = chmParity(pages);

  if (doSeed) {
    const registry = {
      version: 1,
      $comment: 'Structure of the documentation set. Generated skeleton + curated edits.',
      areas: Object.fromEntries(AREAS.map((a) => [a, { title: a, audience: AUDIENCE[a], noindex: NOINDEX_AREAS.includes(a) }])),
      pages,
      exclude: existing.exclude ?? {},
      waivers: existing.waivers ?? {},
    };
    fs.mkdirSync(path.dirname(REGISTRY_FILE), { recursive: true });
    fs.writeFileSync(REGISTRY_FILE, JSON.stringify(registry, null, 2) + '\n', 'utf8');
    console.log(`seeded ${Object.keys(pages).length} pages -> ${rel(REGISTRY_FILE)}`);
  }

  // keep registry.json in step with the tree: new pages are added, curated fields preserved
  if (!doCheck && !doSeed) {
    const stored = existing.pages ?? {};
    const needsSync = Object.keys(pages).some((id) => !stored[id]);
    if (needsSync) {
      const registry = {
        version: 1,
        $comment: 'Structure of the documentation set. Generated skeleton + curated edits.',
        areas: Object.fromEntries(AREAS.map((a) => [a, { title: a, audience: AUDIENCE[a], noindex: NOINDEX_AREAS.includes(a) }])),
        pages,
        exclude: existing.exclude ?? {},
        waivers: existing.waivers ?? {},
      };
      fs.writeFileSync(REGISTRY_FILE, JSON.stringify(registry, null, 2) + '\n', 'utf8');
      console.log(`registry.json synced: ${Object.keys(stored).length} -> ${Object.keys(pages).length} pages`);
    }
  }

  const indexPath = path.join(DOCS, 'help', 'index.json');
  const index = genIndexJson(pages);
  const targets = new Map();
  targets.set('docs/docfx.json', JSON.stringify(genDocfxJson(), null, 2) + '\n');
  targets.set('docs/toc.yml', genNavbar());
  for (const [p, text] of genTocs(pages)) targets.set(`docs/${p}`, text);
  targets.set('docs/help/index.json', JSON.stringify(index, null, 2) + '\n');
  targets.set('docs/help/page-meta.json', JSON.stringify(genPageMeta(index), null, 2) + '\n');
  targets.set('docs/admin/index.md', genDashboard(pages, index, parity));
  targets.set('src/t3-react/features/documentation/utils/docNav.generated.ts', genAppNav(pages));

  let drift = 0;
  for (const [p, text] of targets) {
    const full = path.join(ROOT, p);
    const same = fs.existsSync(full) && fs.readFileSync(full, 'utf8') === text;
    if (doCheck) {
      if (!same) { console.log(`DRIFT ${p}`); drift++; }
    } else if (!same) {
      fs.mkdirSync(path.dirname(full), { recursive: true });
      fs.writeFileSync(full, text, 'utf8');
      console.log(`wrote ${p}`);
    }
  }

  console.log(`\npages ${index.pages.length} (ship ${index.counts.ship}) | CHM claims ${parity.claimed}`);
  for (const p of parity.problems) console.log(`  parity: ${p}`);
  if (parity.shippedNotClaimed.length) console.log(`  ship:true but unclaimed by any CHM manifest: ${parity.shippedNotClaimed.length}`);
  if (doCheck) {
    console.log(drift ? `\n${drift} file(s) out of date - run: npm run docs:registry` : '\nregistry outputs are up to date');
    if (drift || parity.problems.length) process.exitCode = 1;
  }
}

main();
