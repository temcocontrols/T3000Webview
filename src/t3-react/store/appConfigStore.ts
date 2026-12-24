/**
 * App Config Store
 *
 * Holds the build identity of the running exe (title, exe name, control DLL, log name, version,
 * locale) that Rust serves at `GET /api/app-config` — see `services/appConfigService.ts`.
 *
 * Rule: an empty property keeps today's default, so the UI behaves exactly as before when the
 * host does not answer (older exe, plain browser dev, `source: 'fallback'`).
 */

import { create } from 'zustand';
import {
  appConfigExeName,
  appConfigString,
  appConfigTitle,
  EMPTY_APP_CONFIG,
  readCachedAppConfig,
  fetchAppConfig,
  refreshAppConfig,
  type AppConfigResponse,
  type AppConfigSource,
} from '../services/appConfigService';

export interface AppConfigState {
  config: Record<string, string | number | undefined>;
  source: AppConfigSource | 'pending';
  loaded: boolean;
  /** Load once (session-cached first paint, then the API). */
  load: () => Promise<void>;
  /** Re-read from the host (`POST /api/app-config/refresh`). */
  refresh: () => Promise<void>;
}

function applyDocumentTitle(config: Record<string, string | number | undefined>): void {
  const title = typeof config?.AppTitleString === 'string' ? config.AppTitleString : '';
  if (title && typeof document !== 'undefined') {
    document.title = title;
  }
}

/** While the host is still starting, the API answers `fallback` — retry a few times, then stop. */
const MAX_RETRIES = 3;
const RETRY_MS = 4000;
let retries = 0;
let retryTimer: ReturnType<typeof setTimeout> | null = null;

function scheduleRetry(retry: () => Promise<void>): void {
  if (retries >= MAX_RETRIES || retryTimer) return;
  retries += 1;
  retryTimer = setTimeout(() => {
    retryTimer = null;
    void retry();
  }, RETRY_MS);
}

export const useAppConfigStore = create<AppConfigState>((set, get) => ({
  config: readCachedAppConfig()?.config ?? EMPTY_APP_CONFIG.config,
  source: 'pending',
  loaded: false,

  load: async () => {
    if (get().loaded && get().source === 'ffi') return; // nothing left to learn
    const cached = readCachedAppConfig();
    if (cached) {
      set({ config: cached.config, source: cached.source });
      applyDocumentTitle(cached.config);
    }
    const response: AppConfigResponse = await fetchAppConfig();
    if (response.source === 'ffi') retries = MAX_RETRIES; // stop retrying on success
    set({ config: response.config, source: response.source, loaded: true });
    applyDocumentTitle(response.config);
    if (response.source !== 'ffi') scheduleRetry(() => get().load());
  },

  refresh: async () => {
    const response = await refreshAppConfig();
    set({ config: response.config, source: response.source, loaded: true });
    applyDocumentTitle(response.config);
  },
}));

/** Convenience selectors (each keeps the caller's default when the host sent nothing). */
export const appConfigSelectors = {
  appTitle: (s: AppConfigState, fallback = '') =>
    appConfigTitle({ source: 'fallback', config: s.config }, fallback),
  appExeName: (s: AppConfigState, fallback = '') =>
    appConfigExeName({ source: 'fallback', config: s.config }, fallback),
  version: (s: AppConfigState) => appConfigString({ source: 'fallback', config: s.config }, 'Version'),
  locale: (s: AppConfigState) => {
    const v = s.config?.Locale;
    return typeof v === 'number' ? v : 0;
  },
};
