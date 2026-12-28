/**
 * App branding — show the running build's own name instead of the shipped "T3000".
 *
 * The UI and the documentation are written for T3000, but the build the user runs may carry
 * another identity (`AppConfig.props` → `MY_*` macros in C++ → control message 23 →
 * `GET /api/app-config` → `appConfigStore`):
 *
 *   "T3000 Building Automation System" → AppTitleString   ("T1111 Building Automation System")
 *   "T3000.exe"                        → AppExeOutputName ("T1111.exe")
 *   "T3000" (whole word, prose only)   → AppOutputName    ("T1111")
 *
 * Never rewritten: `T3000.db`, `T3000_*`, `T3000*`, `T3000-x` (file/symbol names), `/api/t3000/...`
 * and `t3000_*` (lowercase, and the match is case-sensitive).
 *
 * With no config (browser dev, older exe, `source: "fallback"`) the text is returned untouched,
 * so everything keeps saying "T3000".
 */

export interface AppBrand {
  /** `AppTitleString` — e.g. "T1111 Building Automation System" */
  title: string;
  /** `AppOutputName` / `AppOutputString` — e.g. "T1111" */
  name: string;
  /** `AppExeOutputName` — e.g. "T1111.exe" */
  exe: string;
}

export type AppBrandConfig = Record<string, string | number | undefined> | undefined;

/** Read the branding values out of an app-config object. `null` when the host sent nothing. */
export function brandFromConfig(config: AppBrandConfig): AppBrand | null {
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
 * (`T3000-x`), not followed by `.<word>` (`T3000.db`; `T3000.exe` is handled separately),
 * and not a path segment (`<host-repo>/T3000/global_function.cpp`).
 */
const PRODUCT_WORD = /(?<![/\\])\bT3000\b(?![\w-])(?!\.\w)(?![/\\])/g;

/** Brand one run of prose. */
export function brandProse(text: string, brand: AppBrand): string {
  let out = text;
  if (brand.title) out = out.replace(/T3000 Building Automation System/g, brand.title);
  if (brand.exe) out = out.replace(/T3000\.exe/g, brand.exe);
  if (brand.name) {
    out = out.replace(PRODUCT_WORD, brand.name);
    // The docs use the `<app>` placeholder so the markdown stays portable; in the app it
    // resolves to the name of the running build (`<app>` → "T1111", `<app>.exe` → "T1111.exe").
    out = out.replace(/<app>\.exe/g, brand.exe || `${brand.name}.exe`);
    out = out.replace(/<app>/g, brand.name);
    // Heading slugs: keep `#t3000-something` links pointing at the branded heading.
    const slug = brand.name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '');
    if (slug && slug !== 't3000') out = out.replace(/#t3000-/g, `#${slug}-`);
  }
  return out;
}

/** Brand a plain-text label / message. `brand === null` → the text is returned untouched. */
export function brandText(text: string, brand: AppBrand | null): string {
  if (!brand || !text) return text;
  return brandProse(text, brand);
}
