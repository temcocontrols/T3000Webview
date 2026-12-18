/**
 * Stored drawing background colors are attacker-controlled once an operator imports a JSON
 * drawing or a Design Hub backup. The hub preview and the compare view must not run script
 * from that color in the app origin.
 *
 * ProjectCard only mounts DrawingPreview, and only when the drawing has shapes. These tests
 * go through that same preview, and through CompareDrawings (the project detail compare,
 * including a snapshot of the imported drawing). The HVAC canvas assigns the color to
 * fillStyle and is not an HTML sink, so it is not covered here.
 */
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';

import { CompareDrawings } from '../../../src/t3-react/features/design-hub/components/CompareDrawings';
import { DrawingPreview } from '../../../src/t3-react/features/design-hub/components/DrawingPreview';
import { designHubService } from '../../../src/t3-react/features/design-hub/services/designHubService';
import { hasDrawingContent } from '../../../src/t3-react/features/design-hub/services/shapePreview';
import type { HubProject } from '../../../src/t3-react/features/design-hub/types';

const MARKER = '__t3DrawingBgXss';

function handlerSource(): string {
  return `window.${MARKER}=(window.${MARKER}||0)+1`;
}

function payloads(): { name: string; color: string }[] {
  const js = handlerSource();
  return [
    {
      name: 'img error handler breaks out of the fill quote',
      color: `red"><img src="x" onerror="${js}">`,
    },
    {
      name: 'img error handler breaks out of the svg element',
      color: `red"></svg><img src="x" onerror="${js}">`,
    },
    {
      name: 'svg load handler breaks out of the fill quote',
      color: `red"><svg xmlns="http://www.w3.org/2000/svg" onload="${js}"></svg>`,
    },
  ];
}

function drawingRecord(color: string) {
  return {
    name: 'Plant schematic',
    description: 'Imported drawing',
    typeId: 'hvac-schematic',
    width: 400,
    height: 300,
    backgroundColor: color,
    shapes: [
      {
        id: 'duct-1',
        type: 'rectangle',
        x: 12,
        y: 18,
        width: 80,
        height: 30,
        style: { fill: '#2a9d8f', stroke: '#1d3557' },
      },
    ],
  };
}

function jsonFile(name: string, data: unknown): File {
  return new File([JSON.stringify(data)], name, { type: 'application/json' });
}

function markerCount(): number {
  const value = (window as unknown as Record<string, unknown>)[MARKER];
  return typeof value === 'number' ? value : 0;
}

function resetMarker(): void {
  (window as unknown as Record<string, unknown>)[MARKER] = 0;
}

function chromeBin(): string | null {
  const candidates = [
    '/opt/google/chrome/chrome',
    '/usr/bin/google-chrome-stable',
    '/usr/bin/google-chrome',
    '/usr/bin/chromium-browser',
    '/usr/bin/chromium',
  ];
  return candidates.find((path) => existsSync(path)) ?? null;
}

/**
 * Load the preview markup the way the hub inserts it (HTML parsing of the rendered fragment)
 * and report how many times the injected handler ran.
 * Returns null when no Chrome binary is available.
 */
function scriptRunsInBrowser(fragment: string): number | null {
  const bin = chromeBin();
  if (!bin) return null;
  const dir = mkdtempSync(join(tmpdir(), 't3-bg-xss-'));
  try {
    const htmlPath = join(dir, 'preview.html');
    const page = `<!DOCTYPE html><html><body><div id="host">${fragment}</div><div id="out">pending</div><script>setTimeout(function(){document.getElementById("out").textContent="fired="+(window.${MARKER}||0);},200);</script></body></html>`;
    writeFileSync(htmlPath, page);
    const result = spawnSync(
      bin,
      [
        '--headless=new',
        '--disable-gpu',
        '--no-sandbox',
        '--disable-dev-shm-usage',
        `--user-data-dir=${join(dir, 'profile')}`,
        '--virtual-time-budget=1500',
        '--dump-dom',
        htmlPath,
      ],
      { encoding: 'utf8', timeout: 20000 }
    );
    const match = result.stdout.match(/fired=(\d+)/);
    if (!match) {
      throw new Error(
        `browser did not report whether the preview ran a script (status ${result.status}): ${(result.stderr || '').slice(0, 300)}`
      );
    }
    return Number(match[1]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/**
 * happy-dom creates the injected element and its handler attribute, but HTMLImageElement
 * never fires error on a failed load. Dispatching the event uses happy-dom's own
 * attribute-handler evaluation (the same path a fired event takes).
 */
function runHandlerAttributes(root: ParentNode): void {
  root.querySelectorAll('*').forEach((el) => {
    for (const attr of Array.from(el.attributes)) {
      if (!attr.name.toLowerCase().startsWith('on') || attr.name.length < 3) continue;
      el.dispatchEvent(new Event(attr.name.slice(2)));
    }
  });
}

async function mount(node: React.ReactNode): Promise<{ host: HTMLDivElement; root: Root }> {
  const host = document.createElement('div');
  document.body.appendChild(host);
  const root = createRoot(host);
  await act(async () => {
    root.render(node);
  });
  return { host, root };
}

async function unmount(view: { host: HTMLDivElement; root: Root }): Promise<void> {
  await act(async () => {
    view.root.unmount();
  });
  view.host.remove();
}

async function expectFragmentDoesNotRun(fragment: string): Promise<void> {
  const browserFired = scriptRunsInBrowser(fragment);
  if (browserFired !== null) {
    expect(browserFired).toBe(0);
  }
  const probe = document.createElement('div');
  probe.innerHTML = fragment;
  document.body.appendChild(probe);
  try {
    resetMarker();
    runHandlerAttributes(probe);
    expect(markerCount()).toBe(0);
  } finally {
    probe.remove();
  }
}

async function expectPreviewsDoNotRun(projects: HubProject[], drawings: unknown[]): Promise<void> {
  const views: { host: HTMLDivElement; root: Root }[] = [];
  try {
    for (const project of projects) {
      views.push(await mount(<DrawingPreview project={project} />));
    }
    for (const drawing of drawings) {
      views.push(await mount(<CompareDrawings a={drawing} b={drawing} nameA="Current" nameB="Imported" />));
    }
    for (const view of views) {
      await expectFragmentDoesNotRun(view.host.innerHTML);
    }
  } finally {
    for (const view of views) {
      await unmount(view);
    }
  }
}

describe('stored drawing background color cannot run script in hub previews', () => {
  beforeEach(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    localStorage.clear();
    resetMarker();
  });

  afterEach(() => {
    localStorage.clear();
    document.body.innerHTML = '';
  });

  it('still previews a normal background color', async () => {
    const imported = await designHubService.importFile(
      jsonFile('plant.json', drawingRecord('#1a73e8'))
    );
    const project = designHubService.listProjects().find((item) => item.id === imported.drawingId);
    expect(project).toBeTruthy();
    expect(hasDrawingContent(project!)).toBe(true);

    const preview = await mount(<DrawingPreview project={project!} />);
    const compare = await mount(
      <CompareDrawings
        a={designHubService.getHvacDrawingsRaw()[imported.drawingId]}
        b={designHubService.getHvacDrawingsRaw()[imported.drawingId]}
      />
    );
    try {
      expect(preview.host.querySelector('svg')).not.toBeNull();
      expect(compare.host.querySelector('svg')).not.toBeNull();
      await expectFragmentDoesNotRun(preview.host.innerHTML);
      await expectFragmentDoesNotRun(compare.host.innerHTML);
    } finally {
      await unmount(preview);
      await unmount(compare);
    }
  });

  it.each(payloads())(
    'does not run script after importFile when the hub preview and compare view render ($name)',
    async ({ color }) => {
      let drawingId: string | null = null;
      try {
        const imported = await designHubService.importFile(jsonFile('plant.json', drawingRecord(color)));
        drawingId = imported.drawingId;
      } catch {
        drawingId = null;
      }

      const projects = designHubService.listProjects().filter((item) => item.source === 'hvac');
      const raw = designHubService.getHvacDrawingsRaw();
      const drawings = Object.values(raw);

      if (drawingId && raw[drawingId]) {
        const snapshot = designHubService.saveSnapshot(drawingId, 'imported');
        if (snapshot) drawings.push(snapshot.drawing);
      }

      await expectPreviewsDoNotRun(projects, drawings);
    }
  );

  it.each(payloads())(
    'does not run script after importHub restores a backup whose background color is hostile ($name)',
    async ({ color }) => {
      const record = {
        ...drawingRecord(color),
        id: 'drawing-shared',
        createdAt: new Date().toISOString(),
        updatedAt: new Date().toISOString(),
      };
      try {
        await designHubService.importHub(
          jsonFile('hub-backup.json', { hvacDrawings: { [record.id]: record } })
        );
      } catch {
        /* a fix may reject the backup */
      }

      const projects = designHubService.listProjects().filter((item) => item.source === 'hvac');
      const drawings = Object.values(designHubService.getHvacDrawingsRaw());
      if (designHubService.getHvacDrawingsRaw()[record.id]) {
        const snapshot = designHubService.saveSnapshot(record.id, 'restored');
        if (snapshot) drawings.push(snapshot.drawing);
      }

      await expectPreviewsDoNotRun(projects, drawings);
    }
  );
});
