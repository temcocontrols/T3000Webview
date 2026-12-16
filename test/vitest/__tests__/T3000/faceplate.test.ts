/**
 * Home faceplate binding — pure-logic tests (issue #508).
 *
 * The cases mirror the acceptance criteria and the binding test plan
 * (`Documentation/faceplate/06-test-plan.md` §3 B1..B19) for the parts that do
 * not need a device or a browser:
 *   - deviceModel        model resolution, channel counts, channel → point map
 *   - faceplateBinding   row → channel state, fault decode, mode, formatting
 *   - devicePortActivity MISC health block (Action 17 / entryType 96) parsing
 *
 * Firmware sources of truth are quoted in the module headers; where a test
 * asserts a number it names the firmware table it comes from.
 */
import { describe, expect, it } from 'vitest';
import {
  DEFAULT_FALLBACK_MODEL,
  buildChannelMap,
  describeChannelMap,
  getMiniTypeDisplayName,
  getProductClassInfo,
  matchDeviceModel,
  resolveDeviceModel,
  resolveDeviceModelFromRecord,
} from '@t3-react/shared/services/deviceModel';
import {
  formatChannelMode,
  formatChannelValue,
  pointRowIndex,
  summarisePointRows,
  toChannelStates,
  type FaceplatePointRow,
} from '@t3-react/shared/services/faceplateBinding';
import { parsePortActivity } from '@t3-react/shared/services/devicePortActivityApi';

const ONLINE = { online: true };

/** 400-byte MISC block with the network-health markers set (Str_MISC, ud_str.h:1200-1222). */
function miscBlock(): number[] {
  const bytes = new Array<number>(400).fill(0);
  bytes[0] = 0x55;
  bytes[1] = 0xff;
  bytes[146] = 0x55;
  return bytes;
}

function writeUint32(bytes: number[], offset: number, value: number): void {
  bytes[offset] = value & 0xff;
  bytes[offset + 1] = (value >>> 8) & 0xff;
  bytes[offset + 2] = (value >>> 16) & 0xff;
  bytes[offset + 3] = (value >>> 24) & 0xff;
}

function writeUint16(bytes: number[], offset: number, value: number): void {
  bytes[offset] = value & 0xff;
  bytes[offset + 1] = (value >>> 8) & 0xff;
}

describe('deviceModel — model resolution (B1, B2, B3, B12)', () => {
  it('resolves the T3-BB from mini_type 1 and 5 (BIG_MINIPANEL / MINIPANELARM)', () => {
    for (const miniType of [1, 5]) {
      const match = matchDeviceModel({ miniType });
      expect(match?.rule).toBe('mini_type');
      expect(match?.model.label).toBe('T3-BB');
      expect(match?.model.inCount).toBe(32);
      expect(match?.model.doCount).toBe(12);
      expect(match?.model.aoCount).toBe(12);
      expect(match?.model.layoutId).toBe('T3-BB');
      expect(match?.model.isFallback).toBe(false);
    }
  });

  it('resolves the T3-LB from mini_type 2 / 6', () => {
    const match = matchDeviceModel({ miniType: 2 });
    expect(match?.model.label).toBe('T3-LB');
    expect(match?.model.inCount).toBe(16);
    expect(match?.model.doCount).toBe(6);
    expect(match?.model.aoCount).toBe(4);
  });

  it('resolves a TSTAT11 from mini_type 31', () => {
    const match = matchDeviceModel({ miniType: 31 });
    expect(match?.model.label).toBe('TSTAT11');
    expect(match?.model.inCount).toBe(10);
    expect(match?.model.doCount).toBe(5);
    expect(match?.model.aoCount).toBe(2);
  });

  it('falls through to product_class_id when mini_type is unknown (B4)', () => {
    const match = matchDeviceModel({ miniType: 999, productClassId: 50 });
    expect(match?.rule).toBe('product_class');
    expect(match?.model.label).toBe('CM5');
    expect(match?.model.inCount).toBe(18);
    expect(match?.model.doCount).toBe(10);
    expect(match?.model.aoCount).toBe(0);
  });

  it('falls through to the product name as the last rule (TSTAT11 name, no settings)', () => {
    const match = matchDeviceModel({ productName: 'T3-TSTAT11' });
    expect(match?.rule).toBe('name');
    expect(match?.model.label).toBe('TSTAT11');
    expect(match?.model.inCount).toBe(10);
  });

  it('returns null for an unidentified device (→ DEFAULT_FALLBACK_MODEL)', () => {
    expect(matchDeviceModel({ productName: 'T3-NB-ESP' })).toBeNull();
    expect(resolveDeviceModel({ productName: 'T3-NB-ESP' })).toBeNull();
    expect(resolveDeviceModelFromRecord(null)).toBeNull();
    expect(DEFAULT_FALLBACK_MODEL.isFallback).toBe(true);
    expect(DEFAULT_FALLBACK_MODEL.inCount).toBe(32);
    expect(DEFAULT_FALLBACK_MODEL.doCount).toBe(12);
    expect(DEFAULT_FALLBACK_MODEL.aoCount).toBe(12);
  });

  it('uses max_in / max_out for ESP32 T3 series from fw 63.7 (B12)', () => {
    // The firmware constant is `ESP32_IO_COUNT_REDEFINE_VERSION = 637`, compared
    // as fw_main * 10 + fw_sub (so 63.7, i.e. 637 — not 6.37, which would be 97).
    const modern = matchDeviceModel({
      miniType: 1,
      productClassId: 88,
      fwMain: 63,
      fwSub: 7,
      maxIn: 24,
      maxOut: 10,
    });
    expect(modern?.model.inCount).toBe(24);
    expect(modern?.model.doCount).toBe(10);
    expect(modern?.model.aoCount).toBe(0);

    const older = matchDeviceModel({
      miniType: 1,
      productClassId: 88,
      fwMain: 63,
      fwSub: 6,
      maxIn: 24,
      maxOut: 10,
    });
    expect(older?.model.inCount).toBe(32);
    expect(older?.model.doCount).toBe(12);
    expect(older?.model.aoCount).toBe(12);
  });

  it('names the mini_type the way the firmware does and the PM_* class for diagnostics', () => {
    expect(getMiniTypeDisplayName(1)).toBe('T3-BB(Asix)');
    expect(getMiniTypeDisplayName(5)).toBe('T3-BB');
    expect(getMiniTypeDisplayName(31)).toBe('TSTAT11');
    expect(getMiniTypeDisplayName(999)).toBe('Unknown (999)');
    expect(getProductClassInfo(88)?.constant).toBe('PM_ESP32_T3_SERIES');
    expect(getProductClassInfo(35)?.constant).toBe('PM_MINIPANEL');
    expect(getProductClassInfo(null)).toBeNull();
  });
});

describe('deviceModel — channel map (B5, B6, B7)', () => {
  const bb = matchDeviceModel({ miniType: 1 })!.model;
  const map = buildChannelMap(bb);

  it('builds all 56 T3-BB channels', () => {
    expect(map).toHaveLength(56);
    expect(map.filter((ref) => ref.kind === 'UI')).toHaveLength(32);
    expect(map.filter((ref) => ref.kind === 'DO')).toHaveLength(12);
    expect(map.filter((ref) => ref.kind === 'AO')).toHaveLength(12);
  });

  it('maps UI n → input n-1, DO n → output n-1, AO n → output doCount+n-1', () => {
    expect(map.find((ref) => ref.id === 'UI1')).toMatchObject({
      kind: 'UI',
      pointType: 'input',
      index: 0,
      pointNumber: 1,
    });
    expect(map.find((ref) => ref.id === 'UI32')).toMatchObject({ index: 31, pointNumber: 32 });
    expect(map.find((ref) => ref.id === 'DO1')).toMatchObject({
      kind: 'DO',
      pointType: 'output',
      index: 0,
      pointNumber: 1,
    });
    expect(map.find((ref) => ref.id === 'DO12')).toMatchObject({ index: 11, pointNumber: 12 });
    expect(map.find((ref) => ref.id === 'AO1')).toMatchObject({
      kind: 'AO',
      pointType: 'output',
      index: 12,
      pointNumber: 13,
    });
    expect(map.find((ref) => ref.id === 'AO12')).toMatchObject({ index: 23, pointNumber: 24 });
  });

  it('describes the map for the diagnostics card', () => {
    expect(describeChannelMap(bb)).toBe(
      'UI1..UI32 → IN1..IN32 · DO1..DO12 → OUT1..OUT12 · AO1..AO12 → OUT13..OUT24'
    );
  });
});

describe('faceplateBinding — row → channel state', () => {
  const bb = matchDeviceModel({ miniType: 1 })!.model;
  const channelMap = buildChannelMap(bb);

  const inputs: FaceplatePointRow[] = [
    { inputIndex: 0, fValue: 1000, digitalAnalog: 0, status: 0 },
    { inputIndex: 1, fValue: 26400, units: '°C', digitalAnalog: 1, range: 4, rangeField: 4, status: 0 },
  ];
  const outputs: FaceplatePointRow[] = [
    { outputIndex: 0, fValue: 0, hwSwitchStatus: 1, autoManual: 0, status: 0 },
    { outputIndex: 1, fValue: 0, hwSwitchStatus: 1, autoManual: 0, status: 0 },
    { outputIndex: 12, fValue: 5000, digitalAnalog: 1, status: 0 },
  ];
  const states = toChannelStates(channelMap, inputs, outputs, ONLINE);

  it('binds rows by row index (UI n-1 / DO n-1 / AO doCount+n-1)', () => {
    expect(states.UI1.hasRow).toBe(true);
    expect(states.UI1.rawValue).toBe(1000);
    expect(states.UI1.value).toBe(1);
    expect(states.UI1.on).toBe(true);
    expect(formatChannelValue(states.UI1)).toBe('ON');
    expect(states.DO1.hasRow).toBe(true);
    expect(states.DO12.hasRow).toBe(false);
    expect(states.AO1.hasRow).toBe(true);
    expect(states.AO1.rawValue).toBe(5000);
    expect(formatChannelValue(states.AO1)).toBe('5.00');
  });

  it('formats an analog input with its units (value = raw / 1000)', () => {
    expect(states.UI2.value).toBeCloseTo(26.4, 5);
    expect(formatChannelValue(states.UI2)).toBe('26.40 °C');
    expect(states.UI2.on).toBe(true);
    expect(states.UI2.alarm).toBe(false);
  });

  it('marks a channel without a point row as read-only with the reason', () => {
    expect(states.DO12.writable).toBe(false);
    expect(states.DO12.readOnlyReason).toBe('No point data for this channel');
    expect(states.DO1.writable).toBe(true);
    expect(states.UI1.writable).toBe(false); // only DO is writable from the faceplate
  });

  it('blocks writes when offline, when the DB is read-only or for a sub-device', () => {
    const offline = toChannelStates(channelMap, inputs, outputs, { online: false });
    expect(offline.DO1.writable).toBe(false);
    expect(offline.DO1.readOnlyReason).toBe('Device is offline');

    const blocked = toChannelStates(channelMap, inputs, outputs, { online: true, writesBlocked: true });
    expect(blocked.DO1.readOnlyReason).toBe('Database writes are blocked');

    const sub = toChannelStates(channelMap, inputs, outputs, { online: true, subDevice: true });
    expect(sub.DO1.readOnlyReason).toBe('Points are managed by the parent device');
  });

  it('decodes the packed input status: low nibble 1 = Open, 2 = Shorted, jumper bits ignored (B17)', () => {
    const rows: FaceplatePointRow[] = [
      { inputIndex: 0, fValue: 0, digitalAnalog: 1, range: 4, rangeField: 4, status: 65 }, // 0x41 → Open
      { inputIndex: 1, fValue: 0, digitalAnalog: 1, range: 4, rangeField: 4, status: 16 }, // 0x10 → normal
      { inputIndex: 2, fValue: 0, digitalAnalog: 1, range: 0, rangeField: 0, status: 65 }, // range 0 → ignored
      { inputIndex: 3, fValue: 0, digitalAnalog: 0, range: 0, rangeField: 0, status: 2 }, // Shorted? range 0 → ignored
      { inputIndex: 4, fValue: 0, digitalAnalog: 1, range: 4, rangeField: 4, status: 2 }, // 0x02 → Shorted
    ];
    const s = toChannelStates(channelMap, rows, [], ONLINE);
    expect(s.UI1.faultText).toBe('Open');
    expect(s.UI1.alarm).toBe(true);
    expect(s.UI2.faultText).toBeNull();
    expect(s.UI2.alarm).toBe(false);
    expect(s.UI3.faultText).toBeNull();
    expect(s.UI4.faultText).toBeNull();
    expect(s.UI5.faultText).toBe('Shorted');
  });

  it('decodes the output status: 1 = Alarm, 0 = normal', () => {
    const rows: FaceplatePointRow[] = [
      { outputIndex: 0, fValue: 1000, status: 1 },
      { outputIndex: 1, fValue: 1000, status: 0 },
    ];
    const s = toChannelStates(channelMap, [], rows, ONLINE);
    expect(s.DO1.faultText).toBe('Alarm');
    expect(s.DO1.alarm).toBe(true);
    expect(s.DO2.faultText).toBeNull();
    expect(s.DO2.alarm).toBe(false);
  });

  it('derives the output mode: HOA switch, then manual value (MAN-ON / MAN-OFF), else Auto', () => {
    const rows: FaceplatePointRow[] = [
      { outputIndex: 0, fValue: 1000, hwSwitchStatus: 0, autoManual: 0 }, // HOA at MAN-OFF
      { outputIndex: 1, fValue: 1000, hwSwitchStatus: 2, autoManual: 0 }, // HOA at MAN-ON
      { outputIndex: 2, fValue: 1000, hwSwitchStatus: 1, autoManual: 1 }, // manual, value ON
      { outputIndex: 3, fValue: 0, hwSwitchStatus: 1, autoManual: 1 }, // manual, value OFF
      { outputIndex: 4, fValue: 1000, hwSwitchStatus: 1, autoManual: 0 }, // Auto, value ON
    ];
    const s = toChannelStates(channelMap, [], rows, ONLINE);
    expect(s.DO1.mode).toBe('off');
    expect(s.DO2.mode).toBe('hand');
    expect(s.DO3.mode).toBe('hand');
    expect(s.DO4.mode).toBe('off');
    expect(s.DO5.mode).toBe('auto');
    expect(formatChannelMode(s.DO1.mode)).toBe('MAN-OFF');
    expect(formatChannelMode(s.DO2.mode)).toBe('MAN-ON');
    expect(formatChannelMode(s.DO5.mode)).toBe('Auto');
  });

  it('marks an analog input as Manual when autoManual is set', () => {
    const rows: FaceplatePointRow[] = [
      { inputIndex: 0, fValue: 21000, units: '°C', digitalAnalog: 1, range: 4, autoManual: 1 },
    ];
    const s = toChannelStates(channelMap, rows, [], ONLINE);
    expect(s.UI1.mode).toBe('manual');
    expect(formatChannelMode(s.UI1.mode)).toBe('Manual');
  });

  it('finds the row index from the explicit field or the IN/OUT point id', () => {
    expect(pointRowIndex({ inputIndex: 7 }, 'input')).toBe(7);
    expect(pointRowIndex({ inputId: 'IN5' }, 'input')).toBe(4);
    expect(pointRowIndex({ outputIndex: '12' }, 'output')).toBe(12);
    expect(pointRowIndex({ outputId: 'OUT13' }, 'output')).toBe(12);
    expect(pointRowIndex({}, 'input')).toBeNull();
  });

  it('summarises the loaded point rows for the diagnostics card', () => {
    expect(summarisePointRows(outputs, 'output')).toEqual({ count: 3, range: '0..12' });
    expect(summarisePointRows([], 'input')).toEqual({ count: 0, range: null });
  });
});

describe('devicePortActivityApi — MISC health block (B14, B15)', () => {
  it('parses rx / tx / collision / packet error / timeout for the three COM ports', () => {
    const bytes = miscBlock();
    writeUint32(bytes, 147, 11); // COM1 rx
    writeUint32(bytes, 151, 22); // COM2 rx
    writeUint32(bytes, 155, 33); // COM3 rx
    writeUint32(bytes, 159, 101); // COM1 tx
    writeUint32(bytes, 167, 303); // COM3 tx
    writeUint16(bytes, 171, 5); // COM1 collision
    writeUint16(bytes, 177, 7); // COM1 packet error
    writeUint16(bytes, 183, 9); // COM1 timeout

    const snapshot = parsePortActivity(bytes);
    expect(snapshot).not.toBeNull();
    expect(snapshot!.com).toHaveLength(3);
    expect(snapshot!.com[0]).toEqual({ rx: 11, tx: 101, collision: 5, packetError: 7, timeout: 9 });
    expect(snapshot!.com[1].rx).toBe(22);
    expect(snapshot!.com[2].tx).toBe(303);
  });

  it('returns null when the block markers are wrong (firmware READ_MISC copy bug) (B15)', () => {
    const wrongFlag = miscBlock();
    wrongFlag[0] = 0x00;
    expect(parsePortActivity(wrongFlag)).toBeNull();

    const wrongNetFlag = miscBlock();
    wrongNetFlag[146] = 0x00;
    expect(parsePortActivity(wrongNetFlag)).toBeNull();

    expect(parsePortActivity(new Array<number>(399).fill(0))).toBeNull();
  });
});
