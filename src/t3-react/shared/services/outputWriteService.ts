/**
 * Output point write for the faceplate rockers — the same path the Outputs page uses.
 *
 * `PUT /api/t3_device/outputs/{serial}/{index}` (output_update_routes.rs
 * `update_output_full`) sends Action 16 (UPDATE_WEBVIEW_LIST) with the complete
 * record and then saves the row to the database. The firmware multiplies `value`
 * by 1000 (BACnetWebView.cpp:2697), so `value` here is the engineering value.
 *
 * The database copy is corrected right after with the database-only endpoint
 * (`PUT …/db`) because `update_output_full` stores the payload value (engineering)
 * where the rows keep the ×1000 value — without this the Outputs page would show
 * 0.00 until the next device poll.
 */

import { API_BASE_URL } from '@t3-react/config/constants';
import type { FaceplatePointRow } from './faceplateBinding';

export interface OutputWriteRequest {
  serialNumber: number;
  /** 0-based output index (OUT1 = 0). */
  index: number;
  /** Engineering value — 1 = ON, 0 = OFF for a digital output. */
  value: number;
  /** Auto/Manual code to send: 0 = Auto, 1 = Manual. */
  autoManual?: number;
  row: FaceplatePointRow;
}

function toInt(value: unknown, fallback = 0): number {
  const n = parseInt(String(value ?? ''), 10);
  return Number.isFinite(n) ? n : fallback;
}

function toFloat(value: unknown, fallback = 0): number {
  const n = parseFloat(String(value ?? ''));
  return Number.isFinite(n) ? n : fallback;
}

export async function writeOutputPoint(request: OutputWriteRequest): Promise<void> {
  const { serialNumber, index, value, autoManual, row } = request;

  const payload = {
    fullLabel: row.fullLabel ?? '',
    label: row.label ?? '',
    value,
    range: toInt(row.rangeField ?? row.range),
    autoManual: autoManual ?? toInt(row.autoManual),
    control: toInt(row.control),
    digitalAnalog: toInt(row.digitalAnalog),
    lowVoltage: toFloat(row.lowVoltage),
    highVoltage: toFloat(row.highVoltage),
    pwmPeriod: toInt(row.pwmPeriod),
    calibrationSign: toInt(row.calibrationSign),
    calibrationH: toInt(row.calibrationH),
    calibrationL: toInt(row.calibrationL),
  };

  const response = await fetch(
    `${API_BASE_URL}/api/t3_device/outputs/${serialNumber}/${index}`,
    {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    }
  );

  if (!response.ok) {
    const errorText = await response.text().catch(() => '');
    throw new Error(`Device write failed: HTTP ${response.status}${errorText ? ` ${errorText}` : ''}`);
  }

  // Align the database row with the firmware's internal value (× 1000).
  const rawValue = value * 1000;
  try {
    await fetch(`${API_BASE_URL}/api/t3_device/outputs/${serialNumber}/${index}/db`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ ...payload, value: rawValue }),
    });
  } catch {
    // Best effort: the next device poll overwrites the row with the device value.
  }
}
