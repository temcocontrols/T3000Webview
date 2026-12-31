/**
 * Schedule API + the field rules the desktop Schedules table applies:
 *   - "SCH1" → device index 0 (what the write route expects)
 *   - C++ prints 0 as OFF and 1 as ON for Output / State1 / State2
 *   - a holiday override reads "(none)" or "AR1" … "AR4"
 *
 * The weekly ON/OFF time grid is desktop-only, so it is not part of this layer.
 */

import { API_BASE_URL } from '@t3-react/config/constants';
import type { SchedulePoint } from '../types/schedule.types';

/** "SCH1" → 0 (the device index the write routes expect), anything else → -1. */
export const scheduleIndexOf = (scheduleId?: string): number => {
  const match = /^SCH(\d+)$/i.exec(scheduleId ?? '');
  return match ? parseInt(match[1], 10) - 1 : -1;
};

/** C++ prints 0 as OFF and 1 as ON. */
export const onOffText = (value?: string): 'ON' | 'OFF' => {
  const text = String(value ?? '').trim().toLowerCase();
  return text === '1' || text === 'on' ? 'ON' : 'OFF';
};

/** "AR2" → 2, "(none)" / empty → 0. */
export const holidayNumber = (label?: string): number => {
  const match = /(\d+)/.exec(String(label ?? ''));
  return match ? parseInt(match[1], 10) : 0;
};

export const holidayLabel = (value: number): string => (value > 0 ? `AR${value}` : '');

export async function fetchSchedules(serial: number): Promise<SchedulePoint[]> {
  const response = await fetch(`${API_BASE_URL}/api/t3_device/devices/${serial}/schedules`);
  if (!response.ok) throw new Error(`HTTP error! status: ${response.status}`);
  const result = await response.json();
  return Array.isArray(result?.schedules) ? (result.schedules as SchedulePoint[]) : [];
}

/** One schedule field → Action 16 → device (same route the desktop table writes to). */
export async function putScheduleField(
  serial: number,
  index: number,
  payload: Record<string, string | number>
): Promise<void> {
  const response = await fetch(`${API_BASE_URL}/api/t3_device/schedules/${serial}/${index}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  });
  if (!response.ok) {
    throw new Error(`HTTP error! status: ${response.status} ${await response.text()}`);
  }
}
