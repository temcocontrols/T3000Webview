/**
 * App Config boot file (classic Vue app)
 *
 * Reads the build identity of the running exe from `GET /api/app-config` (AppConfig.props →
 * `MY_*` macros in C++ → control message action 23 → cached in Rust). Only the title is applied
 * here; a missing/empty value leaves the build-time `<title>` untouched, so nothing changes when
 * the host does not answer (browser dev, older exe).
 */

import { boot } from 'quasar/wrappers';
import { appConfigTitle, fetchAppConfig } from '../../t3-react/services/appConfigService';
import { brand, setAppBrand } from '../brand';

export default boot(async ({ app }) => {
  // `$brand('…')` in templates — the running build's name, or the text unchanged.
  app.config.globalProperties.$brand = brand;

  try {
    const config = await fetchAppConfig();
    setAppBrand(config.config);
    const title = appConfigTitle(config);
    if (title && typeof document !== 'undefined') {
      document.title = title;
    }
  } catch {
    /* the UI keeps its own default title */
  }
});
