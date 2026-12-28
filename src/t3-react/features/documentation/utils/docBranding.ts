/**
 * Doc branding
 *
 * The documentation markdown is written for the default product ("T3000"), but the build the
 * user is running may carry another identity (`AppConfig.props` → `MY_*` macros in C++ → control
 * message 23 → `GET /api/app-config` → `appConfigStore`). When the docs are rendered in the app
 * we swap the identity words for the values of the running build:
 *
 *   "T3000 Building Automation System" → AppTitleString   ("T1111 Building Automation System")
 *   "T3000.exe"                        → AppExeOutputName ("T1111.exe")
 *   "T3000" (whole word)               → AppOutputName    ("T1111")
 *
 * What is never rewritten:
 *   - fenced code blocks (identifiers live there) — except labels: the MCP server key
 *     (`"mcpServers": { "T3000": { … } }`) and the product name used as prose inside a
 *     diagram or comment (`── T3000 API ──`), see `brandFenced`
 *   - `T3000.db`, `T3000_*`, `T3000*`, `T3000-x` (file/symbol names, not branding) — these
 *     hold in code too, where only the delimited whole word `T3000` is branded
 *   - `/api/t3000/...`, `t3000_*` tool names (lowercase, untouched by the case-sensitive match)
 *
 * Heading anchors: a branded heading (`## What is T3000?` → `## What is T1111?`) produces a new
 * slug, so in-doc links that point at the old one (`#t3000-…` → `#t1111-…`) are rewritten too.
 * App routes (`/#/t3000/...`) use `#/` and are not affected.
 *
 * With no config (browser dev, older exe, `source: "fallback"`) the markdown is returned as-is,
 * so the page keeps saying "T3000".
 */

import { brandFromConfig, brandProse, type AppBrand, type AppBrandConfig } from '../../../shared/brand';

export type DocBrand = AppBrand;
export type DocBrandConfig = AppBrandConfig;

/** Read the branding values out of an app-config object. `null` when the host sent nothing. */
export const docBrandFromConfig = brandFromConfig;

/**
 * A fenced block is verbatim, with two exceptions that are labels rather than code:
 *   - the MCP client server key: `"mcpServers": { "T3000": { … } }` (also written lowercase)
 *   - the product name used as prose inside a diagram or a comment: `── T3000 API ──`,
 *     `# FDD for T3000`, `→ T3000 backend`
 *
 * Identifiers keep their name: the word is only swapped when delimiters are whitespace,
 * brackets or box-drawing characters, and it is not glued to a word, dot, slash or dash
 * (`T3000Event`, `T3000_DEVICES`, `T3000.db`, `/T3000/`, `T3000-x`), nor quoted as a value
 * (`"AppOutputName": "T3000"` documents what the config file holds).
 */
function brandFenced(block: string, brand: DocBrand): string {
  let out = block;
  if (brand.title) out = out.replace(/T3000 Building Automation System/g, brand.title);
  if (brand.exe) out = out.replace(/T3000\.exe/g, brand.exe);
  if (brand.name) {
    const key = `"${brand.name}"`;
    out = out
      .replace(/"T3000"(\s*):/g, `${key}$1:`)
      .replace(/"t3000"(\s*):/g, `${key}$1:`)
      .replace(/<app>\.exe/g, brand.exe || `${brand.name}.exe`)
      .replace(/<app>/g, brand.name)
      .replace(/(^|[\s(\[│┌├└─>])T3000(?=$|[\s)\],;:'’])/gm, `$1${brand.name}`);
  }
  return out;
}

/**
 * Brand a markdown document: prose is rewritten, fenced code is left alone (save the MCP
 * server key), and inline code gets the same whole-word swap — the lookaheads in `brandProse`
 * keep `T3000.db`, `T3000_*` and `T3000-x` literal, so only a standalone `T3000` (the product
 * name) changes.
 */
export function brandMarkdown(markdown: string, brand: DocBrand | null): string {
  if (!brand || !markdown) return markdown;

  // split() with a capturing group: even indices = prose, odd indices = code segments
  const segments = markdown.split(/(```[\s\S]*?```|`[^`\n]*`)/g);
  return segments
    .map((segment, index) => {
      if (index % 2 === 0) return brandProse(segment, brand);
      if (segment.startsWith('```')) return brandFenced(segment, brand); // fenced block
      return brandProse(segment, brand); // inline code
    })
    .join('');
}
