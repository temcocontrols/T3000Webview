/**
 * Program API + the rules the desktop Programs grid applies:
 *   - "PRG1" → device index 0
 *   - status ON = running, "1" and "on" both count
 *   - run time: below 50 is milliseconds, 50+ is the desktop's "Endless Loop"
 *
 * The update route rewrites the whole record, so every write sends the current
 * label, auto/manual, status and switch node together.
 */

import { API_BASE_URL } from '@t3-react/config/constants';
import type { ProgramPoint } from '../types/program.types';

/** "PRG1" → 0 (the device index the write route expects), anything else → -1. */
export const programIndexOf = (programId?: string): number => {
  const match = /^PRG(\d+)$/i.exec(programId ?? '');
  return match ? parseInt(match[1], 10) - 1 : -1;
};

/** Status ON = the program is running ("1" and "on" both count). */
export const programIsOn = (status?: string): boolean => {
  const text = String(status ?? '').trim().toLowerCase();
  return text === '1' || text === 'on';
};

/** The device's run time in the words the desktop grid uses. */
export const executionTimeText = (value?: string): string => {
  const text = (value ?? '').trim();
  if (text === '') return '';
  if (text.toLowerCase() === 'endless loop') return 'Endless Loop';
  const ms = parseInt(text, 10);
  if (!Number.isFinite(ms)) return '';
  return ms >= 50 ? 'Endless Loop' : `${ms} ms`;
};

export interface ProgramUpdate {
  programLabel: string;
  /** 0 = Auto, 1 = Manual. */
  autoManual: number;
  /** 0 = OFF, 1 = ON. */
  programStatus: number;
  switchNode: number;
}

/** What a screen may change; the rest of the record travels from the current row. */
export interface ProgramChange {
  programLabel?: string;
  autoManual?: number;
  programStatus?: number;
}

/** The whole record for the update route: the change laid over the current row. */
export function programUpdatePayload(row: ProgramPoint, change: ProgramChange): ProgramUpdate {
  return {
    programLabel: change.programLabel ?? row.programLabel ?? '',
    autoManual:
      change.autoManual ?? (String(row.autoManual ?? '').trim() === '1' ? 1 : 0),
    programStatus: change.programStatus ?? (programIsOn(row.programStatus) ? 1 : 0),
    switchNode: parseInt(String(row.switchNode ?? '0'), 10) || 0,
  };
}

export async function fetchPrograms(serial: number): Promise<ProgramPoint[]> {
  const response = await fetch(`${API_BASE_URL}/api/t3_device/devices/${serial}/programs`);
  if (!response.ok) throw new Error(`HTTP error! status: ${response.status}`);
  const result = await response.json();
  return Array.isArray(result?.programs) ? (result.programs as ProgramPoint[]) : [];
}

/** Full program record → Action 16 → device (PUT /programs/:serial/:index). */
export async function putProgram(serial: number, index: number, payload: ProgramUpdate): Promise<void> {
  const response = await fetch(`${API_BASE_URL}/api/t3_device/programs/${serial}/${index}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  });
  if (!response.ok) {
    throw new Error(`HTTP error! status: ${response.status} ${await response.text()}`);
  }
}
