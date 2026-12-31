/**
 * Regression guard for the desktop hero after the Device state / Binding /
 * channel rows moved into `bindingSummary`: the panel must still print the live
 * wording the dashboard has always shown.
 */
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DeviceInfo } from '@t3-react/shared/types/device';

const device: DeviceInfo = {
  serialNumber: 254459,
  panelId: 3,
  nameShowOnTree: 'T3-BB Lab',
  productName: 'T3-BB',
  productClassId: 88,
  productId: 3,
  protocol: 'BACnet',
  ipAddress: '192.168.1.3',
  status: 'online',
  isOnline: true,
  statusHistory: [true, true, true, true, true],
};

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
    toggleOutput: vi.fn(async () => true),
  }),
}));

vi.mock('@t3-react/shared/hooks/usePageRefresh', () => ({
  usePageRefresh: () => undefined,
}));

vi.mock('@t3-react/store/statusBarStore', () => ({
  useStatusBarStore: (selector: (s: { setMessage: () => void }) => unknown) =>
    selector({ setMessage: vi.fn() }),
}));

vi.mock('./FaceplateHost', () => ({
  FaceplateHost: ({ onSelectChannel }: { onSelectChannel?: (id: string) => void }) => (
    <button type="button" data-testid="plate-channel" onClick={() => onSelectChannel?.('DO1')}>
      DO1
    </button>
  ),
}));

vi.mock('./DeviceFaceplate', () => ({
  faceplateAspectFor: () => 1.9,
}));

import { DeviceHero } from './DeviceHero';

let host: HTMLDivElement;

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
});

afterEach(() => {
  host.remove();
  window.localStorage.clear();
});

const render = async () => {
  await act(async () => {
    createRoot(host).render(
      <DeviceHero
        device={device}
        online
        devices={[device]}
        alarmCount={2}
        onSelectDevice={vi.fn()}
        onRefresh={vi.fn()}
      />,
    );
  });
};

describe('DeviceHero', () => {
  it('renders the Device state rows', async () => {
    await render();
    const text = host.textContent ?? '';
    expect(text).toContain('Device state');
    expect(text).toContain('Outputs ON');
    expect(text).toContain('1 / 12');
    expect(text).toContain('DO1 FAN');
    expect(text).toContain('32 UI · 12 DO · 12 AO');
  });

  it('renders the six Binding diagnostics rows', async () => {
    await render();
    const text = host.textContent ?? '';
    for (const key of ['Type', 'Model', 'Map', 'Points', 'Why', 'Read']) {
      expect(text).toContain(key);
    }
    expect(text).toContain('mini_type 3 (T3-BB) · fw 3.0');
    expect(text).toContain('matched 56/56');
  });

  it('opens the channel card with the shared details', async () => {
    await render();
    const plate = host.querySelector('[data-testid="plate-channel"]') as HTMLButtonElement;
    await act(async () => {
      plate.click();
    });
    const text = host.textContent ?? '';
    expect(text).toContain('Supply fan (FAN)');
    expect(text).toContain('ON · raw 1000');
    expect(text).toContain('Auto (physical)');
    expect(text).toContain('writable — click the rocker to toggle');
  });
});
