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

export default boot(async () => {
  try {
    const config = await fetchAppConfig();
    const title = appConfigTitle(config);
    if (title && typeof document !== 'undefined') {
      document.title = title;
    }
  } catch {
    /* the UI keeps its own default title */
  }
});
