/**
 * The phone program page relies on the same rules as the desktop grid:
 * "PRG1" → index 0, ON/1 = running, run time below 50 is ms and 50+ is the
 * endless-loop mark.
 */
import { describe, expect, it } from 'vitest';
import {
  executionTimeText,
  programIndexOf,
  programIsOn,
  programUpdatePayload,
} from './programApi';

describe('programIndexOf', () => {
  it('maps PRGn to the device index', () => {
    expect(programIndexOf('PRG1')).toBe(0);
    expect(programIndexOf('prg16')).toBe(15);
    expect(programIndexOf('')).toBe(-1);
    expect(programIndexOf('nope')).toBe(-1);
  });
});

describe('programIsOn', () => {
  it('reads ON and 1 as running', () => {
    expect(programIsOn('ON')).toBe(true);
    expect(programIsOn('1')).toBe(true);
    expect(programIsOn('OFF')).toBe(false);
    expect(programIsOn(undefined)).toBe(false);
  });
});

describe('executionTimeText', () => {
  it('formats the run time the way the grid does', () => {
    expect(executionTimeText('12')).toBe('12 ms');
    expect(executionTimeText('49')).toBe('49 ms');
    expect(executionTimeText('50')).toBe('Endless Loop');
    expect(executionTimeText('endless loop')).toBe('Endless Loop');
    expect(executionTimeText('')).toBe('');
    expect(executionTimeText('abc')).toBe('');
  });
});

describe('programUpdatePayload', () => {
  it('lays the change over the current row', () => {
    const row = {
      serialNumber: 1,
      programId: 'PRG1',
      programLabel: 'AHU',
      autoManual: '1',
      programStatus: 'ON',
      switchNode: '2',
    };
    expect(programUpdatePayload(row, { programStatus: 0 })).toEqual({
      programLabel: 'AHU',
      autoManual: 1,
      programStatus: 0,
      switchNode: 2,
    });
    expect(programUpdatePayload(row, { programLabel: 'Boiler', autoManual: 0 })).toEqual({
      programLabel: 'Boiler',
      autoManual: 0,
      programStatus: 1,
      switchNode: 2,
    });
  });
});
