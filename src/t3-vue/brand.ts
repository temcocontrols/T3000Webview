/**
 * Vue-side branding — the running build's own name instead of the shipped "T3000".
 *
 * The same rules as the React helper (`src/t3-react/shared/brand.ts`): `T3000 Building Automation
 * System` → `AppTitleString`, `T3000.exe` → `AppExeOutputName`, whole-word `T3000` → `AppOutputName`;
 * identifiers (`T3000.db`, `T3000_*`, `/api/t3000/...`, `t3000_*`) are never touched.
 *
 * Templates use the global `$brand` registered in `boot/appConfig.ts`:
 *   <label>{{ $brand('T3000') }}</label>
 * Before the host answers (or when it never does) `$brand` returns the text unchanged, so the UI
 * keeps saying "T3000".
 */

import { ref } from 'vue';
import { brandFromConfig, brandProse, type AppBrand, type AppBrandConfig } from '../t3-react/shared/brand';

/** Reactive so templates re-render the moment the config arrives. */
export const appBrand = ref<AppBrand | null>(null);

export function setAppBrand(config: AppBrandConfig): void {
  appBrand.value = brandFromConfig(config);
}

/** Brand one label. `appBrand` empty → returns the text unchanged. */
export function brand(text: string): string {
  return appBrand.value ? brandProse(text, appBrand.value) : text;
}
