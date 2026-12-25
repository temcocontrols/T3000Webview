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
 *   "T3000" (whole word, prose only)   → AppOutputName    ("T1111")
 *
 * What is never rewritten:
 *   - fenced code blocks, inline code (identifiers live there) — except the MCP client
 *     snippets, where the server key (`"mcpServers": { "T3000": { … } }`) is a name the
 *     user picks, so it follows the build as well
 *   - `T3000.db`, `T3000_*`, `T3000*`, `T3000-x` (file/symbol names, not branding)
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
 * A fenced block is verbatim, with one exception: the MCP client snippets key the server by
 * the product name (`"mcpServers": { "T3000": { … } }`, also written lowercase), and that
 * key is a label for the user, not an identifier — it follows the build.
 */
function brandFenced(block: string, brand: DocBrand): string {
  if (!brand.name) return block;
  const key = `"${brand.name}"`;
  return block
    .replace(/"T3000"(\s*):/g, `${key}$1:`)
    .replace(/"t3000"(\s*):/g, `${key}$1:`);
}

/**
 * Brand a markdown document: prose is rewritten, fenced code is left alone (save the MCP
 * server key), and inside inline code only the exe file name is replaced (a file name, not
 * an identifier).
 */
export function brandMarkdown(markdown: string, brand: DocBrand | null): string {
  if (!brand || !markdown) return markdown;

  // split() with a capturing group: even indices = prose, odd indices = code segments
  const segments = markdown.split(/(```[\s\S]*?```|`[^`\n]*`)/g);
  return segments
    .map((segment, index) => {
      if (index % 2 === 0) return brandProse(segment, brand);
      if (segment.startsWith('```')) return brandFenced(segment, brand); // fenced block
      return brand.exe ? segment.replace(/T3000\.exe/g, brand.exe) : segment; // inline code
    })
    .join('');
}
