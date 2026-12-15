/**
 * Project Catalog — unified loader for the Design Hub dashboard.
 *
 * Each drawing engine persists projects DIFFERENTLY, so each is a "source"
 * behind a common interface:
 *
 *   - EEZ / LVGL : saved by the Rust backend under `<data_root>/project/<name>/`
 *                  (listed via `GET /api/eez-studio/projects`).
 *   - HVAC       : primary = localStorage (`t3-hvac-drawings`, UNCHANGED);
 *                  a disk mirror under `<ResourceFile/webview/t3web>/t3-hvac/<id>/<id>.json` is
 *                  written on save (best-effort via `/api/design-hub`), and
 *                  listing from it is gated behind `HVAC_LIST_FROM_DISK`.
 *   - Simulator  : no real project storage yet → excluded.
 *
 * The dashboard's "recent / project history" is driven by `loadRealProjects()`,
 * i.e. the REAL created projects on disk (not fake seeds).
 */

import type { HubProject } from '../types';
import { getDrawingType } from '../drawingTypes';
import { designerPath } from '@t3-react/features/designer/kinds';
import { getDeviceBinding } from 'project-editor/build/device-binding';

export interface EezProjectEntry {
  folder: string;
  name: string;
  file_path: string;
  lvgl_version: string | null;
  size: number;
  modified: number;
  pages?: number;
  widgets?: number;
}

export interface HvacDrawingEntry {
  id: string;
  name: string;
  updated_at: number;
  size: number;
}

const EEZ_PROJECTS_URL = '/api/eez-studio/projects';
const HVAC_DRAWINGS_URL = '/api/design-hub/hvac-drawings';

/**
 * When true, the HVAC project list is read from the disk folder
 * (`<ResourceFile/webview/t3web>/t3-hvac/<id>/<id>.json`). For now (folder untested) the dashboard
 * lists HVAC from localStorage; flip this once the disk path is verified.
 */
const HVAC_LIST_FROM_DISK = false;

function iso(secs: number): string {
  const ms = secs > 0 ? secs * 1000 : Date.now();
  return new Date(ms).toISOString();
}

function eezToHubProject(e: EezProjectEntry): HubProject {
  const type = getDrawingType('lvgl-9-5');
  // A project imported via "Load from Device" (or deployed) carries a device
  // binding keyed by its file path → surface it so the card shows it as bound
  // (and opens Deploy, not Bind).
  const binding = getDeviceBinding(e.file_path);
  return {
    id: `eez:${e.folder}`,
    name: e.name,
    description: e.lvgl_version
      ? `LVGL ${e.lvgl_version} project`
      : 'EEZ Studio project',
    typeId: 'lvgl-9-5',
    engine: type.engine,
    createdAt: iso(e.modified),
    updatedAt: iso(e.modified),
    serialNumber: binding?.serialNumber,
    status: binding?.status ?? (binding?.serialNumber ? 'bound' : 'local'),
    source: 'eez',
    openPath: `${designerPath('lvgl-9-5')}?open=${encodeURIComponent(e.file_path)}`,
    lvglVersion: e.lvgl_version ?? undefined,
    folder: e.folder,
    fileSize: e.size,
    pages: e.pages,
    widgets: e.widgets,
  };
}

function hvacDiskToHubProject(d: HvacDrawingEntry): HubProject {
  const type = getDrawingType('hvac-schematic');
  return {
    id: d.id,
    name: d.name || d.id,
    typeId: 'hvac-schematic',
    engine: type.engine,
    createdAt: iso(d.updated_at),
    updatedAt: iso(d.updated_at),
    status: 'local',
    source: 'hvac',
    openPath: designerPath('hvac-schematic', d.id),
  };
}

/** fetch() with an AbortController timeout so a dead backend never hangs the load. */
async function fetchJson(url: string, timeoutMs = 8000): Promise<Response> {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    return await fetch(url, { signal: ctrl.signal });
  } finally {
    clearTimeout(timer);
  }
}

async function fetchEezProjects(): Promise<HubProject[]> {
  const r = await fetchJson(EEZ_PROJECTS_URL);
  if (!r.ok) throw new Error(`HTTP ${r.status}`);
  const data = await r.json();
  const list: EezProjectEntry[] = data?.projects ?? [];
  return list.map(eezToHubProject);
}

async function fetchHvacDiskDrawings(): Promise<HubProject[]> {
  const r = await fetchJson(HVAC_DRAWINGS_URL);
  if (!r.ok) throw new Error(`HTTP ${r.status}`);
  const data = await r.json();
  const list: HvacDrawingEntry[] = data?.drawings ?? [];
  return list.map(hvacDiskToHubProject);
}

/** Persist an HVAC drawing to disk (best-effort mirror of localStorage). */
export async function saveHvacDrawingToDisk(
  id: string,
  drawing: unknown
): Promise<boolean> {
  try {
    const r = await fetch(`${HVAC_DRAWINGS_URL}/${encodeURIComponent(id)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: typeof drawing === 'string' ? drawing : JSON.stringify(drawing),
    });
    return r.ok;
  } catch {
    return false;
  }
}

/** Delete an HVAC drawing folder on disk (best-effort). */
export async function deleteHvacDrawingOnDisk(id: string): Promise<boolean> {
  try {
    const r = await fetch(`${HVAC_DRAWINGS_URL}/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    });
    return r.ok;
  } catch {
    return false;
  }
}

/** Delete a real EEZ project folder on disk. */
export async function deleteEezProjectOnDisk(folder: string): Promise<boolean> {
  try {
    // `allowProject=true`: this is the user asking for the project to be deleted (hub → Delete project).
    // The backend refuses to remove project data without it — see `guard_project_delete` in
    // `api/src/eez_studio/mod.rs`.
    const r = await fetch(
      `/api/eez-studio/delete-recursive?path=${encodeURIComponent(
        'project/' + folder
      )}&force=true&allowProject=true`,
      { method: 'DELETE' }
    );
    return r.ok;
  } catch {
    return false;
  }
}

/**
 * Duplicate a real EEZ/LVGL project on disk: copy its `.eez-project` into a new
 * `project/<copyName>/<copyName>.eez-project`. The folder name is the project
 * name (the hub lists the file stem), so `copyName` becomes the card name. The
 * staging folders (`device-import`, `device-export`) are derived and not copied.
 */
export async function duplicateEezProjectOnDisk(
  folder: string,
  copyName: string
): Promise<string | null> {
  try {
    const list = await fetchJson(EEZ_PROJECTS_URL);
    if (!list.ok) return null;
    const data = await list.json();
    const src: EezProjectEntry | undefined = (data?.projects ?? []).find(
      (p: EezProjectEntry) => p.folder === folder
    );
    if (!src?.file_path) return null;

    const source = await fetchJson(
      `/api/eez-studio/read-text-file?path=${encodeURIComponent(src.file_path)}`,
      20000
    );
    if (!source.ok) return null;
    const text = await source.text();

    // The folder name becomes the project name — strip what a folder name cannot hold.
    const base = (copyName || '').replace(/[\\/:*?"<>|]/g, '').trim() || `${folder} (copy)`;
    let newFolder = base;
    for (let n = 2; n < 100; n++) {
      const probe = await fetchJson(
        `/api/eez-studio/file-exists?path=${encodeURIComponent('project/' + newFolder)}`
      );
      const body = probe.ok ? await probe.json() : { exists: true };
      if (!body?.exists) break;
      newFolder = `${base} (${n})`;
    }

    const made = await fetch('/api/eez-studio/make-folder', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ path: 'project/' + newFolder }),
    });
    if (!made.ok) return null;

    const wrote = await fetch(
      `/api/eez-studio/write-text-file?path=${encodeURIComponent(
        `project/${newFolder}/${newFolder}.eez-project`
      )}`,
      { method: 'POST', body: text }
    );
    return wrote.ok ? newFolder : null;
  } catch {
    return null;
  }
}

/**
 * Load the REAL created project list across engines.
 * - EEZ/LVGL: from disk via the backend.
 * - HVAC: from localStorage (`t3-hvac-drawings`) FOR NOW — the proven source.
 *   The disk mirror (`<ResourceFile/webview/t3web>/t3-hvac/<id>/<id>.json`) is still written on save,
 *   but we only start LISTING from it once it's tested: flip `HVAC_LIST_FROM_DISK`.
 * - Simulator: excluded (no real storage yet).
 */
export async function loadRealProjects(
  localHvac: HubProject[] = []
): Promise<{ projects: HubProject[]; backendOnline: boolean }> {
  // EEZ/LVGL — real on-disk projects.
  let backendOnline = true;
  const eez = await fetchEezProjects().catch(() => {
    backendOnline = false;
    return [] as HubProject[];
  });

  // HVAC — localStorage for now; disk folder once tested (see flag above).
  let hvac: HubProject[];
  if (HVAC_LIST_FROM_DISK) {
    const hvacDisk = await fetchHvacDiskDrawings().catch(() => [] as HubProject[]);
    const byId = new Map<string, HubProject>();
    for (const p of localHvac) {
      if (p.source === 'hvac') byId.set(p.id, p);
    }
    for (const p of hvacDisk) {
      byId.set(p.id, p);
    }
    hvac = [...byId.values()];
  } else {
    hvac = localHvac.filter((p) => p.source === 'hvac');
  }

  const all = [...eez, ...hvac];
  return {
    projects: all.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)),
    backendOnline,
  };
}
