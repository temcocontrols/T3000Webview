/**
 * One-shot generator: produces src/t3-mobile/styles/mobile.css from the approved
 * mock, so the real phone shell can never drift from docs/design/t3-mobile.
 *
 *   · :root            -> .t3m              (tokens, scoped)
 *   · html[data-theme] -> .t3m[data-theme]  (dark tokens, scoped)
 *   · every other rule -> prefixed with .t3m, but only for the components the
 *     phone screens actually use
 */
const fs = require('fs');
const path = require('path');

const SRC = 'docs/design/t3-mobile/mock.css';
const OUT = 'src/t3-mobile/styles/mobile.css';

const KEEP = new Set([
  'shell', 'appbar', 'appbar-unified', 'appbar-actions', 'titles', 'icon-btn', 'badge', 'tabbar', 'tab',
  'content', 'card', 'card-list', 'list', 'row', 'lead', 'text', 'reading', 'chev', 'switch',
  'search', 'chips', 'chip', 'pill', 'muted', 'section-head', 'hint', 'empty', 'nav-note',
  'device-card',
  'btn', 'btn-row', 'kv', 'form', 'form-actions', 'point-head', 'stepper',
  'tabstrip', 'tab-btn', 'opt', 'opt-list', 'opt-group', 'mark', 'nm', 'cd',
  'rp-head', 'rp-top', 'rp-flags', 'rp-label', 'rp-name', 'rp-cat', 'rp-stats', 'rp-num',
  'hero', 'hero-single', 'hero-row', 'hero-stats', 'hv', 'value', 'sub', 'label',
  'pill-on-brand', 'tags', 'tag', 'snap', 'stats', 'alarm', 'sev', 'ico', 'ack', 't',
  'fn', 'fn-card', 'fn-row', 'grid-cards', 'mini', 'head', 'count', 'mi',
  'device-chip', 'dot', 'names', 'page-lead', 'actions', 'action',
  'profile', 'avatar', 'who', 'tool-row', 'chart-card', 'chart-legend', 'skeleton',
  'stat-row', 'timeline', 'timeline-labels', 'tagset', 'tagstrip',
]);

const css = fs.readFileSync(SRC, 'utf8');

const firstClass = (selector) => {
  const s = selector.trim();
  if (!s.startsWith('.') && !s.startsWith(':') && !s.startsWith('[')) return null;
  const m = s.match(/\.([a-zA-Z][\w-]*)/);
  return m ? m[1] : null;
};

const prefixSelector = (selector) =>
  selector
    .split(',')
    .map((part) => {
      const trimmed = part.trim();
      if (!trimmed) return null;
      if (trimmed === ':root') return '.t3m';
      if (trimmed.startsWith('html[data-theme="dark"]')) {
        const rest = trimmed.replace('html[data-theme="dark"]', '').trim();
        if (!rest) return '.t3m[data-theme="dark"]';
        if (rest === 'body' || rest.startsWith('body ')) return null;
        return `.t3m[data-theme="dark"] ${rest}`;
      }
      return `.t3m ${trimmed}`;
    })
    .filter(Boolean)
    .join(',\n');

const keepRule = (selector) => {
  const parts = selector.split(',').map((p) => p.trim()).filter(Boolean);
  if (!parts.length) return false;
  return parts.every((part) => {
    if (part === ':root') return true;
    if (part.startsWith('html[data-theme="dark"]')) return true;
    const cls = firstClass(part);
    return cls ? KEEP.has(cls) : false;
  });
};

/* split the stylesheet into top-level "selector { body }" blocks */
const blocks = [];
let i = 0;
while (i < css.length) {
  const open = css.indexOf('{', i);
  if (open < 0) break;
  const selector = css.slice(i, open).trim();
  let depth = 0;
  let j = open;
  for (; j < css.length; j++) {
    if (css[j] === '{') depth++;
    else if (css[j] === '}') {
      depth--;
      if (depth === 0) break;
    }
  }
  const body = css.slice(open + 1, j);
  blocks.push({ selector, body });
  i = j + 1;
}

const kept = [];for (const { selector, body } of blocks) {
  /* skip comments that ended up attached to the selector */
  const clean = selector.replace(/\/\*[\s\S]*?\*\//g, '').trim();
  if (!clean) continue;
  if (clean.startsWith('@')) continue;
  if (!keepRule(clean)) continue;
  const prefixed = prefixSelector(clean);
  if (!prefixed) continue;
  kept.push(`${prefixed} {${body}}`);
}

const header = `/* ---------------------------------------------------------------------------
   T3 Mobile - generated from docs/design/t3-mobile/mock.css

   Do not hand-edit: run node scripts/gen-mobile-css.cjs after changing the mock.
   Every rule is scoped under .t3m so the desktop layout is untouched, and the
   light/dark token blocks are the mock's own tokens applied to that root.
   --------------------------------------------------------------------------- */

`;

/* The mock sets this on <body>; the shell owns it instead, so only .t3m changes. */
const shell = `
/* the phone canvas: mock body background + text colour, applied to the shell root.
   The mock's .shell rule is the element itself, so the rule below is compound. */
.t3m.shell {
  display: flex;
  flex-direction: column;
  height: 100vh;
  height: 100dvh;
  overflow: hidden;
}
.t3m {
  height: 100vh;
  height: 100dvh;
  overflow: hidden;
  background: #f7f9fc;
  font: var(--body1);
  color: var(--fg1);
  -webkit-font-smoothing: antialiased;
  overscroll-behavior-y: contain;
}
.t3m[data-theme="dark"] {
  background: #161a21;
}
/* mock baseline: anchors never underline, links inside cards inherit the card text colour */
.t3m a {
  color: inherit;
  text-decoration: none;
}
.t3m .section-head a,
.t3m .btn.primary,
.t3m .pill-on-brand {
  color: var(--brand);
}
.t3m .btn.primary,
.t3m .pill-on-brand {
  color: #fff;
}
`;

fs.writeFileSync(OUT, header + kept.join('\n') + shell + '\n');
console.log('wrote', OUT, 'rules:', kept.length);
