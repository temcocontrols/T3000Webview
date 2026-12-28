/**
 * PID loop writes (BAC_PID, entryType 3).
 *
 * Reads go through PanelDataRefreshService (Action 17, GET_WEBVIEW_LIST) — the same 16
 * controller records the desktop BacnetController grid loads.
 *
 * Writes use Action 16 (UPDATE_WEBVIEW_LIST) with `entryType: 3`, which the C++ handles in
 * BacnetWebView.cpp: it starts from the controller record it already holds, applies only the
 * fields present in the request and writes the whole `Str_controller_point` back with
 * WRITEPID_T3000. So a caller sends the field the user touched, nothing else.
 */

import { API_BASE_URL } from '@t3-react/config/constants';

/** `BAC_PID_COUNT` in global_define.h — the device always has 16 loop slots. */
export const PID_LOOP_COUNT = 16;

/** Point reference kind as stored in `Point_T3000::point_type`. */
export const PID_POINT_NONE = 0;
export const PID_POINT_OUTPUT = 1;
export const PID_POINT_INPUT = 2;
export const PID_POINT_VARIABLE = 3;

/** `auto_manual` — BAC_AUTO / BAC_MANUAL in global_define.h. */
export const PID_AUTO = 0;
export const PID_MANUAL = 1;

/** `time_type` — 0 = repeats per hour, 1 = repeats per minute (`PID_Time_Type`). */
export const PID_TIME_HOUR = 0;
export const PID_TIME_MIN = 1;

/** One PID loop, exactly as the device reports it in Action 17. */
export interface PidLoop {
  /** 0-based slot; the grid shows `index + 1`. */
  index: number;
  inputPanel: number;
  /** 0 none, 1 output, 2 input, 3 variable. */
  inputType: number;
  inputNumber: number;
  inputValue: number;
  outputValue: number;
  setpointPanel: number;
  setpointType: number;
  setpointNumber: number;
  setpointValue: number;
  units: number;
  autoManual: number;
  /** 0 = `-` (direct), ≥1 = `+` (reverse). */
  action: number;
  timeType: number;
  proportional: number;
  integral: number;
  /** Derivative, hundredths (0–200 → 0.00–2.00). */
  differential: number;
  bias: number;
}

/** The subset of Action 16 fields a PID write may carry. */
export interface PidLoopPatch {
  auto_manual?: number;
  output_value?: number;
  input_value?: number;
  units?: number;
  /** Direct/reverse flag. Deliberately not `action` — that key carries the webview action id. */
  action_field?: number;
  proportional?: number;
  integral?: number;
  differential?: number;
  bias?: number;
  time_type?: number;
  setpoint_value?: number;
  input_panel?: number;
  input_type?: number;
  input_number?: number;
  setpoint_panel?: number;
  setpoint_type?: number;
  setpoint_number?: number;
}

const FFI_URL = `${API_BASE_URL}/api/t3000/ffi/call`;

function asNumber(value: unknown, fallback = 0): number {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : fallback;
}

/** Turn one Action 17 row into a PidLoop. */
export function toPidLoop(raw: Record<string, any>, fallbackIndex: number): PidLoop {
  return {
    index: asNumber(raw?.index, fallbackIndex),
    inputPanel: asNumber(raw?.input_panel),
    inputType: asNumber(raw?.input_type),
    inputNumber: asNumber(raw?.input_number),
    inputValue: asNumber(raw?.input_value),
    outputValue: asNumber(raw?.output_value),
    setpointPanel: asNumber(raw?.setpoint_panel),
    setpointType: asNumber(raw?.setpoint_type),
    setpointNumber: asNumber(raw?.setpoint_number),
    setpointValue: asNumber(raw?.setpoint_value),
    units: asNumber(raw?.units),
    autoManual: asNumber(raw?.auto_manual),
    action: asNumber(raw?.action),
    timeType: asNumber(raw?.time_type),
    proportional: asNumber(raw?.proportional),
    integral: asNumber(raw?.integral),
    differential: asNumber(raw?.differential),
    bias: asNumber(raw?.bias),
  };
}

/** The 16 empty slots the grid shows before the device answers. */
export function emptyPidLoops(): PidLoop[] {
  return Array.from({ length: PID_LOOP_COUNT }, (_, index) => ({
    index,
    inputPanel: 0,
    inputType: PID_POINT_NONE,
    inputNumber: 0,
    inputValue: 0,
    outputValue: 0,
    setpointPanel: 0,
    setpointType: PID_POINT_NONE,
    setpointNumber: 0,
    setpointValue: 0,
    units: 0,
    autoManual: PID_AUTO,
    action: 0,
    timeType: PID_TIME_HOUR,
    proportional: 0,
    integral: 0,
    differential: 0,
    bias: 0,
  }));
}

/**
 * POST one Action 16 (UPDATE_WEBVIEW_LIST) record.
 *
 * The C++ answers `{"data":{"status":true}}` on success and `{"error":"…"}` when the write
 * was refused (bad index, panel/serial mismatch, device timeout) — that message is raised
 * so the page can show the device's own words.
 */
async function postUpdateRecord(payload: Record<string, unknown>): Promise<void> {
  const response = await fetch(FFI_URL, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      action: 16, // UPDATE_WEBVIEW_LIST
      msgId: `pid-write-${Date.now()}`,
      from: 'react_pidloops',
      ...payload,
    }),
  });

  if (!response.ok) {
    throw new Error(`The device call failed (${response.status} ${response.statusText})`);
  }

  const json = await response.json();
  if (typeof json?.error === 'string' && json.error !== '') {
    throw new Error(json.error);
  }
  if (json?.data?.status !== true) {
    throw new Error('The device did not confirm the write.');
  }
}

/** Write one loop's changed fields (Action 16, entryType BAC_PID). */
export async function writePidLoop(
  serialNumber: number,
  panelId: number,
  entryIndex: number,
  patch: PidLoopPatch
): Promise<void> {
  await postUpdateRecord({
    panelId,
    serialNumber,
    entryType: 3, // BAC_PID
    entryIndex,
    ...patch,
  });
}

/**
 * Write the value of the point a PID loop reads (Action 16, BAC_IN or BAC_VAR).
 *
 * The desktop Value cell does the same (BacnetController.cpp, CONTROLLER_INPUTVALUE): it is
 * the referenced input/variable that is written, not the controller. The C++ record is
 * replaced from this payload, so the whole point record has to travel with it — exactly what
 * the Inputs / Variables pages send.
 */
export async function writePointValue(
  serialNumber: number,
  panelId: number,
  kind: 'input' | 'variable',
  index: number,
  record: Record<string, any>,
  deviceValue: number
): Promise<void> {
  await postUpdateRecord({
    panelId,
    serialNumber,
    entryType: kind === 'input' ? 1 : 2, // BAC_IN / BAC_VAR
    entryIndex: index,
    control: asNumber(record?.control),
    value: deviceValue / 1000, // C++ multiplies by 1000
    description: record?.fullLabel ?? record?.description ?? '',
    label: record?.label ?? '',
    range: asNumber(record?.rangeField ?? record?.range),
    auto_manual: asNumber(record?.autoManual ?? record?.auto_manual),
    filter: asNumber(record?.filterField ?? record?.filter),
    digital_analog: asNumber(record?.digitalAnalog ?? record?.digital_analog),
    calibration_sign: asNumber(record?.calibrationSign ?? record?.sign),
    calibration_h: asNumber(record?.calibrationH),
    calibration_l: asNumber(record?.calibrationL),
    decom: 0,
  });
}
