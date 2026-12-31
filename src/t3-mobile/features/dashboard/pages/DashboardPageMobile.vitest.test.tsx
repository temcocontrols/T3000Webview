/**
 * Regression guard for the phone dashboard: the faceplate page has to render the
 * device head, the state rows and the selected channel's reading, and the write
 * path has to go through the same hook as the desktop faceplate.
 */
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const toggleOutput = vi.fn(async () => true);

const device = {
  serialNumber: 254459,
  panelId: 3,
  nameShowOnTree: 'T3-BB Lab',
  productName: 'T3-BB',
  protocol: 'BACnet',
  ipAddress: '192.168.1.3',
  status: 'online',
  isOnline: true,
};

vi.mock('@t3-react/features/devices/store/deviceTreeStore', () => ({
  useDeviceTreeStore: () => ({
    devices: [device],
    deviceStatuses: new Map([[device.serialNumber, 'online']]),
    selectedDevice: device,
    selectDevice: vi.fn(),
  }),
}));

vi.mock('@t3-react/features/dashboard/hooks/useDashboardHealth', () => ({
  useDashboardHealth: () => ({
    syncHealth: null,
    alarmCount: 2,
    attention: null,
    writesBlocked: false,
    refresh: vi.fn(),
  }),
}));

const state = {
  id: 'DO1',
  kind: 'DO' as const,
  pointType: 'output' as const,
  index: 0,
  pointNumber: 1,
  label: 'FAN',
  fullLabel: 'Supply fan',
  shortLabel: 'FAN',
  value: 1,
  rawValue: 1000,
  units: '',
  digitalAnalog: 0,
  rangeLabel: 'Off/On',
  on: true,
  alarm: false,
  faultText: null,
  mode: 'manual' as const,
  hwSwitch: 'auto' as const,
  autoManual: true,
  writable: true,
  readOnlyReason: null,
  row: null,
};

vi.mock('@t3-react/shared/hooks/useDeviceFaceplate', () => ({
  useDeviceFaceplate: () => ({
    model: { label: 'T3-BB', inCount: 32, doCount: 12, aoCount: 12, isFallback: false },
    modelSource: null,
    channels: [{ id: 'DO1' }],
    states: { DO1: state },
    diagnostics: {
      modelSource: null,
      rule: 'mini_type',
      detail: 'mini_type 3 → T3-BB (32 UI / 12 DO / 12 AO)',
      isFallback: false,
      miniType: 3,
      miniTypeName: 'T3-BB',
      fw: '3.0',
      productClassId: 88,
      productClassLabel: '88 PM_ESP32_T3_SERIES',
      productClassNote: null,
      productName: 'T3-BB',
      nameShowOnTree: 'T3-BB Lab',
      showLabelName: null,
      settingsTried: true,
      settingsOk: true,
      settingsError: null,
      settingsTarget: { panelId: 3, objectInstance: 254459 },
      modelLabel: 'T3-BB',
      inCount: 32,
      doCount: 12,
      aoCount: 12,
      channelMapSummary: 'UI 1-32 → input rows 0-31 · DO 1-12 → output rows 0-11',
      inputRows: 32,
      outputRows: 24,
      inputRange: '0..31',
      outputRange: '0..23',
      channelsMatched: 56,
      channelsTotal: 56,
      lastUpdated: new Date(2026, 0, 1, 10, 30, 0),
      loading: false,
      syncing: false,
      error: null,
    },
    loading: false,
    syncing: false,
    error: null,
    lastUpdated: new Date(2026, 0, 1, 10, 30, 0),
    outputsOn: 1,
    outputsTotal: 12,
    writingChannel: null,
    portActivity: null,
    refresh: vi.fn(async () => undefined),
    toggleOutput,
  }),
}));

// The drawing itself is covered by the desktop dashboard tests; here it only has
// to hand back the channel taps the page reacts to.
vi.mock('@t3-react/features/dashboard/components/FaceplateHost', () => ({
  FaceplateHost: ({ onSelectChannel }: { onSelectChannel?: (id: string) => void }) => (
    <button type="button" data-testid="plate-channel" onClick={() => onSelectChannel?.('DO1')}>
      DO1
    </button>
  ),
}));

vi.mock('@t3-react/features/dashboard/components/DeviceFaceplate', () => ({
  faceplateAspectFor: () => 1.9,
}));

vi.mock('@t3-react/store/statusBarStore', () => ({
  useStatusBarStore: (selector: (s: { setMessage: () => void }) => unknown) =>
    selector({ setMessage: vi.fn() }),
}));

import { DashboardPageMobile } from './DashboardPageMobile';

let host: HTMLDivElement;

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  toggleOutput.mockClear();
});

afterEach(() => {
  host.remove();
});

const render = async () => {
  await act(async () => {
    createRoot(host).render(
      <MemoryRouter initialEntries={['/t3000/dashboard']}>
        <DashboardPageMobile />
      </MemoryRouter>,
    );
  });
};

describe('DashboardPageMobile', () => {
  it('shows the device head, the state rows and the outputs that are on', async () => {
    await render();
    const text = host.textContent ?? '';
    expect(text).toContain('T3-BB Lab');
    expect(text).toContain('SN 254459');
    expect(text).toContain('Online');
    expect(text).toContain('Device state');
    expect(text).toContain('1 / 12');
    expect(text).toContain('DO1 FAN');
    expect(text).toContain('needs attention · all panels');
    expect(text).toContain('lamps lit — digital ON, analog OK');
    expect(text).toContain('32 UI · 12 DO · 12 AO');
  });

  it('carries the same Binding diagnostics as the desktop hero', async () => {
    await render();
    const text = host.textContent ?? '';
    expect(text).toContain('Binding');
    expect(text).toContain('mini_type 3 (T3-BB) · fw 3.0');
    expect(text).toContain('matched 56/56');
    expect(text).toContain('UI 1-32 → input rows 0-31');
    // The dock already owns Inputs / Outputs, so the page must not repeat them.
    expect(text).not.toContain('Every universal input on this panel');
  });

  it('opens the selected channel with its reading and switches it', async () => {
    await render();
    const plate = host.querySelector('[data-testid="plate-channel"]') as HTMLButtonElement;
    await act(async () => {
      plate.click();
    });
    const text = host.textContent ?? '';
    expect(text).toContain('Supply fan (FAN)');
    expect(text).toContain('ON · raw 1000');
    expect(text).toContain('Auto (physical)');

    const toggle = Array.from(host.querySelectorAll('button')).find((b) =>
      (b.textContent ?? '').includes('Switch OFF'),
    ) as HTMLButtonElement;
    await act(async () => {
      toggle.click();
    });
    expect(toggleOutput).toHaveBeenCalledWith('DO1');
  });
});
