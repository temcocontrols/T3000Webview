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
 *   - fenced code blocks, inline code (identifiers live there)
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

export interface DocBrand {
  /** `AppTitleString` — e.g. "T1111 Building Automation System" */
  title: string;
  /** `AppOutputName` / `AppOutputString` — e.g. "T1111" */
  name: string;
  /** `AppExeOutputName` — e.g. "T1111.exe" */
  exe: string;
}

export type DocBrandConfig = Record<string, string | number | undefined> | undefined;

/** Read the branding values out of an app-config object. `null` when the host sent nothing. */
export function docBrandFromConfig(config: DocBrandConfig): DocBrand | null {
  const str = (key: string): string => {
    const value = config?.[key];
    return typeof value === 'string' ? value.trim() : '';
  };
  const title = str('AppTitleString');
  const name = str('AppOutputName') || str('AppOutputString');
  const exe = str('AppExeOutputName');
  if (!title && !name && !exe) return null;
  return { title, name, exe };
}

/**
 * Whole-word "T3000" that is a product name: not followed by a word char or a hyphen
 * (`T3000-x`), and not followed by `.<word>` (`T3000.db`, `T3000.exe` handled separately).
 */
const PRODUCT_WORD = /\bT3000\b(?![\w-])(?!\.\w)/g;

function brandProse(text: string, brand: DocBrand): string {
  let out = text;
  if (brand.title) out = out.replace(/T3000 Building Automation System/g, brand.title);
  if (brand.exe) out = out.replace(/T3000\.exe/g, brand.exe);
  if (brand.name) {
    out = out.replace(PRODUCT_WORD, brand.name);
    // Heading slugs: keep `#t3000-something` links pointing at the branded heading.
    const slug = brand.name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '');
    if (slug && slug !== 't3000') out = out.replace(/#t3000-/g, `#${slug}-`);
  }
  return out;
}

/**
 * Brand a markdown document: prose is rewritten, fenced code is left alone, and inside inline
 * code only the exe file name is replaced (a file name, not an identifier).
 */
export function brandMarkdown(markdown: string, brand: DocBrand | null): string {
  if (!brand || !markdown) return markdown;

  // split() with a capturing group: even indices = prose, odd indices = code segments
  const segments = markdown.split(/(```[\s\S]*?```|`[^`\n]*`)/g);
  return segments
    .map((segment, index) => {
      if (index % 2 === 0) return brandProse(segment, brand);
      if (segment.startsWith('```')) return segment; // fenced block: verbatim
      return brand.exe ? segment.replace(/T3000\.exe/g, brand.exe) : segment; // inline code
    })
    .join('');
}
