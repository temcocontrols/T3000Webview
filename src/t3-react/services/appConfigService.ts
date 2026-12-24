/**
 * App Config Service
 *
 * Build identity of the running exe (title, exe name, control DLL, log name, version, locale).
 * The values start life in `AppConfig.props` on the C++ side (compiled into the exe as `MY_*`
 * macros and returned by control message action 23); Rust caches them and serves:
 *
 *   GET  /api/app-config          -> { source: 'ffi' | 'fallback', config: { ...AppConfig } }
 *   POST /api/app-config/refresh  -> same shape, re-read from the host
 *
 * Contract: an empty / missing field means "the host has no value" — the caller keeps its own
 * default, exactly like the C++ side documents for APP_CONFIG_RES.
 */

import { API_BASE_URL } from '../config/constants';

export type AppConfigSource = 'ffi' | 'fallback';

export interface AppConfigResponse {
  source: AppConfigSource;
  config: Record<string, string | number | undefined>;
}

export const EMPTY_APP_CONFIG: AppConfigResponse = { source: 'fallback', config: {} };

const SESSION_KEY = 't3:app-config';
const TIMEOUT_MS = 4000;

/** A string field of the config, or `''` when the host did not send it. */
export function appConfigString(resp: AppConfigResponse, key: string): string {
  const value = resp?.config?.[key];
  return typeof value === 'string' ? value : '';
}

/** `AppTitleString`, falling back to `fallback` (caller's own default) when empty. */
export function appConfigTitle(resp: AppConfigResponse, fallback = ''): string {
  return appConfigString(resp, 'AppTitleString') || fallback;
}

/** `AppExeOutputName` (e.g. `T3000.exe` / `T1111.exe`), falling back when empty. */
export function appConfigExeName(resp: AppConfigResponse, fallback = ''): string {
  return appConfigString(resp, 'AppExeOutputName') || fallback;
}

/** Last answer we saw, kept for the first paint of the next reload. */
export function readCachedAppConfig(): AppConfigResponse | null {
  try {
    const raw = sessionStorage.getItem(SESSION_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as AppConfigResponse;
    return parsed && typeof parsed === 'object' && parsed.config ? parsed : null;
  } catch {
    return null;
  }
}

function writeCachedAppConfig(resp: AppConfigResponse): void {
  try {
    sessionStorage.setItem(SESSION_KEY, JSON.stringify(resp));
  } catch {
    /* storage full or disabled — the in-memory store still has the value */
  }
}

async function requestConfig(url: string, init?: RequestInit): Promise<AppConfigResponse | null> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), TIMEOUT_MS);
  try {
    const response = await fetch(url, { ...init, signal: controller.signal });
    if (!response.ok) return null;
    const payload = (await response.json()) as AppConfigResponse;
    if (!payload || typeof payload !== 'object' || !payload.config) return null;
    return { source: payload.source === 'ffi' ? 'ffi' : 'fallback', config: payload.config };
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

/** `GET /api/app-config`. Never throws: on failure it answers `EMPTY_APP_CONFIG`. */
export async function fetchAppConfig(): Promise<AppConfigResponse> {
  const result = await requestConfig(`${API_BASE_URL}/api/app-config`);
  if (!result) return readCachedAppConfig() ?? EMPTY_APP_CONFIG;
  writeCachedAppConfig(result);
  return result;
}

/** `POST /api/app-config/refresh` — re-read the identity from the host. */
export async function refreshAppConfig(): Promise<AppConfigResponse> {
  const result = await requestConfig(`${API_BASE_URL}/api/app-config/refresh`, { method: 'POST' });
  if (!result) return fetchAppConfig();
  writeCachedAppConfig(result);
  return result;
}
