/**
 * Point labels for the PID loop grid: the Input / Setpoint columns print the
 * name of the point a loop reads or drives, taken from this device's own
 * input and variable rows.
 *
 * Shared so the desktop grid and the phone page word those names the same way.
 */

import { API_BASE_URL } from '@t3-react/config/constants';
import { INPUT_ANALOG_RANGES, VARIABLE_ANALOG_RANGES, type RangeOption } from '@t3-shared/data/rangeTables';
import { PID_POINT_INPUT, PID_POINT_OUTPUT, PID_POINT_VARIABLE } from '@t3-react/features/pidloops/services/pidLoopService';

export interface PointInfo {
  label: string;
  range: number;
  digitalAnalog: string;
  /** Live value in device units (×1000) — what the Value column shows once the point is picked. */
  value: number;
  /** The record as the API returned it, needed to write the point back. */
  raw: Record<string, any>;
}

export interface PointBook {
  inputs: Map<number, PointInfo>;
  variables: Map<number, PointInfo>;
}

export interface PointRef {
  name: string;
  units: string;
}

export function unitText(table: RangeOption[], value: number): string {
  const option = table.find(entry => entry.value === value);
  const text = option?.unit ?? option?.label ?? '';
  if (text === 'Deg.C') return '\u00b0C';
  if (text === 'Deg.F') return '\u00b0F';
  return text;
}

export function describePoint(book: PointBook, panel: number, type: number, number: number): PointRef {
  if (type === PID_POINT_INPUT) {
    const point = book.inputs.get(number);
    const label = (point?.label ?? '').trim();
    return {
      name: label !== '' ? label : `${panel}-IN${number + 1}`,
      units: point && point.digitalAnalog === '1' ? unitText(INPUT_ANALOG_RANGES, point.range) : '',
    };
  }
  if (type === PID_POINT_VARIABLE) {
    const point = book.variables.get(number);
    const label = (point?.label ?? '').trim();
    return {
      name: label !== '' ? label : `${panel}-VAR${number + 1}`,
      units: point && point.digitalAnalog === '1' ? unitText(VARIABLE_ANALOG_RANGES, point.range) : '',
    };
  }
  if (type === PID_POINT_OUTPUT) {
    return { name: `${panel}-OUT${number + 1}`, units: '' };
  }
  return { name: '', units: '' };
}

const EMPTY_BOOK: PointBook = { inputs: new Map(), variables: new Map() };

/** The device's inputs and variables, keyed by row index. */
export async function loadPointBook(serialNumber: number): Promise<PointBook> {
  try {
    const [inputRes, variableRes] = await Promise.all([
      fetch(`${API_BASE_URL}/api/t3_device/devices/${serialNumber}/input-points`),
      fetch(`${API_BASE_URL}/api/t3_device/devices/${serialNumber}/variable-points`),
    ]);
    const inputJson = inputRes.ok ? await inputRes.json() : { input_points: [] };
    const variableJson = variableRes.ok ? await variableRes.json() : { variable_points: [] };
    return {
      inputs: new Map<number, PointInfo>(
        (inputJson.input_points ?? []).map((point: any) => [
          Number(point.inputIndex),
          {
            label: point.label ?? '',
            range: Number(point.rangeField ?? 0),
            digitalAnalog: String(point.digitalAnalog ?? '0'),
            value: Number(point.fValue ?? 0),
            raw: point,
          },
        ])
      ),
      variables: new Map<number, PointInfo>(
        (variableJson.variable_points ?? []).map((point: any) => [
          Number(point.variableIndex),
          {
            label: point.label ?? '',
            range: Number(point.rangeField ?? 0),
            digitalAnalog: String(point.digitalAnalog ?? '0'),
            value: Number(point.fValue ?? 0),
            raw: point,
          },
        ])
      ),
    };
  } catch {
    return EMPTY_BOOK;
  }
}
