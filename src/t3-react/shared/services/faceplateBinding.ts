/**
 * Faceplate binding — turns the channel map + point rows into per-channel state.
 *
 * Units (verified against the firmware):
 *   - The database / Action 17 `value` is the firmware's internal value: × 1000
 *     (`g_Output_data[..].value` returned as `value` by BACnetWebView.cpp:1877).
 *     The pages display it as `fValue / 1000`.
 *   - Action 16 writes `json["value"].asFloat() * 1000` (BACnetWebView.cpp:2697),
 *     so a write sends the engineering value (1 = ON).
 *   - `decom` is the point state: input 0 Normal / 1 Open / 2 Shorted
 *     (BACnetWebView.cpp:1774), output 0 Normal / 1 Alarm (:1884). It arrives in
 *     the database as the `status` column.
 *
 * Lamp rules (D5 / D6 defaults; colour/blink spec still open):
 *   - UI digital   : lit when the value is ON (raw >= 500, i.e. display >= 0.5)
 *   - UI analog    : lit green while the reading is healthy, red when it faults
 *   - DO           : lit when the value is ON (raw >= 500)
 *   - AO           : lit when the output value is above zero
 *   - any channel  : `alarm` when the status code is a fault (red lamp)
 */

import { getRangeLabel } from '@t3-shared/data/rangeTables';
import type { ChannelRef } from './deviceModel';

/** One point row as returned by `GET /api/t3_device/devices/{sn}/input-points | output-points`. */
export interface FaceplatePointRow {
  inputIndex?: string | number;
  outputIndex?: string | number;
  inputId?: string;
  outputId?: string;
  label?: string;
  fullLabel?: string;
  fValue?: string | number;
  units?: string;
  range?: string | number;
  rangeField?: string | number;
  digitalAnalog?: string | number;
  autoManual?: string | number;
  hwSwitchStatus?: string | number;
  control?: string | number;
  status?: string | number;
  lowVoltage?: string | number;
  highVoltage?: string | number;
  pwmPeriod?: string | number;
  calibrationSign?: string | number;
  calibrationH?: string | number;
  calibrationL?: string | number;
}

/** Rocker position: MAN-OFF, AUTO (or program Manual), MAN-ON. */
export type ChannelMode = 'auto' | 'manual' | 'hand' | 'off';

/** Physical Hand-Off-Auto switch position (`hw_switch_status`: 0 Off, 1 Auto, 2 Hand). */
export type HoaPosition = 'hand' | 'off' | 'auto';

export function formatHoaPosition(position: HoaPosition | null | undefined): string {
  if (position === 'hand') return 'Hand';
  if (position === 'off') return 'Off';
  if (position === 'auto') return 'Auto';
  return 'not reported';
}

export interface ChannelState {
  id: string;
  kind: 'UI' | 'DO' | 'AO';
  pointType: 'input' | 'output';
  /** 0-based row index in the point table. */
  index: number;
  /** 1-based point number (IN1 .. / OUT13 ..). */
  pointNumber: number;
  /** Label shown on the tag strip: fullLabel → label → channel id. */
  label: string;
  fullLabel: string;
  shortLabel: string;
  /** Engineering value (raw / 1000), null when there is no reading. */
  value: number | null;
  /** Firmware value as stored in the database (× 1000). */
  rawValue: number | null;
  units: string;
  digitalAnalog: number;
  rangeLabel: string;
  on: boolean;
  alarm: boolean;
  /** Fault name from the firmware status (`decom`): input Open / Shorted, output Alarm. */
  faultText: string | null;
  mode: ChannelMode;
  /** Physical HOA switch position from the point row (`hwSwitchStatus`); DO only, null when not reported. */
  hwSwitch: HoaPosition | null;
  /** Software switch: true when the point is forced (`autoManual` = 1) — i.e. NOT in auto. */
  autoManual: boolean;
  writable: boolean;
  readOnlyReason: string | null;
  hasRow: boolean;
  row: FaceplatePointRow | null;
}

export interface ChannelStateOptions {
  online: boolean;
  writesBlocked?: boolean;
  subDevice?: boolean;
}

const ON_THRESHOLD_RAW = 500;

function toInt(value: unknown, fallback = 0): number {
  const n = parseInt(String(value ?? ''), 10);
  return Number.isFinite(n) ? n : fallback;
}

function toNumberOrNull(value: unknown): number | null {
  if (value === null || value === undefined || String(value).trim() === '') return null;
  const n = Number(value);
  return Number.isFinite(n) ? n : null;
}

/** 0-based row index of a point row (`inputIndex` / `outputIndex`, or the IN/OUT id). */
export function pointRowIndex(row: FaceplatePointRow, pointType: 'input' | 'output'): number | null {
  const direct = pointType === 'input' ? row.inputIndex : row.outputIndex;
  const parsed = toNumberOrNull(direct);
  if (parsed != null) return parsed;
  const id = String((pointType === 'input' ? row.inputId : row.outputId) ?? '');
  const match = /^[A-Za-z]+(\d+)$/.exec(id.trim());
  if (!match) return null;
  return Math.max(0, parseInt(match[1], 10) - 1);
}

function indexRows(rows: FaceplatePointRow[], pointType: 'input' | 'output'): Map<number, FaceplatePointRow> {
  const map = new Map<number, FaceplatePointRow>();
  for (const row of rows) {
    const index = pointRowIndex(row, pointType);
    if (index == null || map.has(index)) continue;
    map.set(index, row);
  }
  return map;
}

/**
 * Fault name for a point status (`decom` in the firmware).
 *
 * Input `decom` packs two fields (BacnetInput.cpp:1177-1193):
 *   low nibble  (0x0f) = fault: 0 Normal / 1 Open / 2 Shorted
 *   high nibble (0xf0) = input jumper / signal type (NOT a fault)
 * so 16/32/64 are normal when the low nibble is 0, 65 is Open.
 * The firmware also ignores Open/Shorted while the range is 0 / invalid.
 * Output `decom` is plain: 0 = Normal, 1 = Alarm (BacnetOutput.cpp:1118).
 */
function faultTextFor(
  pointType: 'input' | 'output',
  statusCode: string,
  rangeCode: number
): string | null {
  const raw = statusCode.trim();
  if (raw === '') return null;
  const n = parseInt(raw, 10);
  if (!Number.isFinite(n)) return null;

  if (pointType === 'input') {
    const fault = n & 0x0f;
    if (fault === 0) return null;
    if (rangeCode === 0) return null;
    if (fault === 1) return 'Open';
    if (fault === 2) return 'Shorted';
    return `code ${fault}`;
  }
  if (n === 0) return null;
  return n === 1 ? 'Alarm' : `code ${n}`;
}

function resolveMode(
  ref: ChannelRef,
  row: FaceplatePointRow | null,
  rawValue: number | null
): ChannelMode {
  const autoManual = toInt(row?.autoManual, 0);
  if (ref.kind === 'DO') {
    // Software field only (`auto_manual`): Manual ON / Manual OFF / Auto.
    // The physical HOA switch is a SEPARATE field (`hw_switch_status`) — see `hwSwitch`.
    if (autoManual === 1) {
      // Manual mode (what the rocker click writes): the knob position follows the value,
      // MAN-ON right / MAN-OFF left — otherwise the rocker would look unchanged on click.
      return rawValue != null && rawValue >= ON_THRESHOLD_RAW ? 'hand' : 'off';
    }
    return 'auto';
  }
  return autoManual === 1 ? 'manual' : 'auto';
}

function toChannelState(
  ref: ChannelRef,
  row: FaceplatePointRow | null,
  options: ChannelStateOptions
): ChannelState {
  const digitalAnalog = toInt(row?.digitalAnalog, ref.kind === 'AO' ? 1 : 0);
  const rawValue = toNumberOrNull(row?.fValue);
  const value = rawValue == null ? null : rawValue / 1000;
  const units = String(row?.units ?? '').trim();
  const rangeCode = toInt(row?.rangeField ?? row?.range, 0);
  const statusCode = String(row?.status ?? '');
  const faultText = faultTextFor(ref.pointType, statusCode, rangeCode);
  const alarm = faultText != null;

  let on: boolean;
  if (ref.kind === 'UI' && digitalAnalog !== 0) {
    // Analog input: the status lamp reads "healthy reading" (green) / fault (red).
    on = value != null && !alarm;
  } else {
    on = rawValue != null && rawValue >= ON_THRESHOLD_RAW;
  }

  const readOnlyReason = !options.online
    ? 'Device is offline'
    : options.subDevice
      ? 'Points are managed by the parent device'
      : options.writesBlocked
        ? 'Database writes are blocked'
        : !row
          ? 'No point data for this channel'
          : null;

  const shortLabel = String(row?.label ?? '').trim();
  const fullLabel = String(row?.fullLabel ?? '').trim();
  const hwSwitchValue = toNumberOrNull(row?.hwSwitchStatus);
  const hwSwitch: HoaPosition | null =
    ref.kind === 'DO' && hwSwitchValue != null
      ? hwSwitchValue === 2
        ? 'hand'
        : hwSwitchValue === 0
          ? 'off'
          : 'auto'
      : null;

  return {
    id: ref.id,
    kind: ref.kind,
    pointType: ref.pointType,
    index: ref.index,
    pointNumber: ref.pointNumber,
    label: fullLabel || shortLabel || ref.id,
    fullLabel,
    shortLabel,
    value,
    rawValue,
    units,
    digitalAnalog,
    rangeLabel: row ? getRangeLabel(ref.pointType === 'input' ? 'INPUT' : 'OUTPUT', rangeCode, digitalAnalog) : '',
    on,
    alarm,
    faultText,
    mode: resolveMode(ref, row, rawValue),
    hwSwitch,
    autoManual: toInt(row?.autoManual, 0) === 1,
    // Only digital outputs are writable from the faceplate in v1 (AO stays read-only, D19).
    writable: ref.kind === 'DO' && readOnlyReason == null,
    readOnlyReason,
    hasRow: row != null,
    row,
  };
}

/** Build the per-channel state map keyed by channel id (UI1, DO3, A13 …). */
export function toChannelStates(
  channelMap: ChannelRef[],
  inputs: FaceplatePointRow[],
  outputs: FaceplatePointRow[],
  options: ChannelStateOptions
): Record<string, ChannelState> {
  const inputsByIndex = indexRows(inputs, 'input');
  const outputsByIndex = indexRows(outputs, 'output');
  const states: Record<string, ChannelState> = {};
  for (const ref of channelMap) {
    const row =
      (ref.pointType === 'input' ? inputsByIndex : outputsByIndex).get(ref.index) ?? null;
    states[ref.id] = toChannelState(ref, row, options);
  }
  return states;
}

/** "ON" / "OFF" for a digital channel, "12.40 °C" style text for an analog one. */
export function formatChannelValue(state: ChannelState | undefined | null): string {
  if (!state || state.value == null) return '—';
  const isDigital = state.kind === 'UI' ? state.digitalAnalog === 0 : state.kind === 'DO';
  if (isDigital) return state.on ? 'ON' : 'OFF';
  const text = state.value.toFixed(2);
  return state.units ? `${text} ${state.units}` : text;
}

export interface PointRowSummary {
  /** Rows that carry a usable row index. */
  count: number;
  /** "0..63" / "12" — null when there are no rows. */
  range: string | null;
}

/** How many point rows were loaded and which row indexes they cover (diagnostics). */
export function summarisePointRows(
  rows: FaceplatePointRow[],
  pointType: 'input' | 'output'
): PointRowSummary {
  let min = Number.POSITIVE_INFINITY;
  let max = Number.NEGATIVE_INFINITY;
  let count = 0;
  for (const row of rows) {
    const index = pointRowIndex(row, pointType);
    if (index == null) continue;
    count += 1;
    if (index < min) min = index;
    if (index > max) max = index;
  }
  if (count === 0) return { count: 0, range: null };
  return { count, range: min === max ? String(min) : `${min}..${max}` };
}

export function formatChannelMode(mode: ChannelMode): string {
  switch (mode) {
    case 'off':
      return 'MAN-OFF';
    case 'hand':
      return 'MAN-ON';
    case 'manual':
      return 'Manual';
    default:
      return 'Auto';
  }
}
