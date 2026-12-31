/**
 * The mobile schedule pages rely on the same rules as the desktop table:
 * "SCH1" → index 0, 0/1 read as OFF/ON, "(none)" / "ARn" holiday overrides.
 */
import { describe, expect, it } from 'vitest';
import { holidayLabel, holidayNumber, onOffText, scheduleIndexOf } from './scheduleApi';

describe('scheduleIndexOf', () => {
  it('maps SCHn to the device index', () => {
    expect(scheduleIndexOf('SCH1')).toBe(0);
    expect(scheduleIndexOf('sch8')).toBe(7);
    expect(scheduleIndexOf('')).toBe(-1);
    expect(scheduleIndexOf('nope')).toBe(-1);
  });
});

describe('onOffText', () => {
  it('reads the device 0/1 as OFF/ON', () => {
    expect(onOffText('1')).toBe('ON');
    expect(onOffText('on')).toBe('ON');
    expect(onOffText('0')).toBe('OFF');
    expect(onOffText(undefined)).toBe('OFF');
  });
});

describe('holiday overrides', () => {
  it('round-trips the ARn label', () => {
    expect(holidayNumber('AR3')).toBe(3);
    expect(holidayNumber('')).toBe(0);
    expect(holidayLabel(3)).toBe('AR3');
    expect(holidayLabel(0)).toBe('');
  });
});
