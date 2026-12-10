/**
 * Auto/Manual, in one place.
 *
 * The device stores the mode as a number, and its constants read backwards from
 * the word: `BAC_AUTO = 0`, `BAC_MANUAL = 1` (`T3000\global_define.h:380-381`;
 * `BacnetVariable.cpp:294-300` prints 0 as "Auto" and 1 as "Manual", and writes
 * the same number to BACnet `Out_Of_Service`). Auto means the device program may
 * write the point; Manual means it may not.
 *
 * The program and schedule tables are written with the words by some paths and
 * with `"0"`/`"1"` by others, so both shapes are accepted here.
 */

/** `true` = Auto, `false` = Manual, `undefined` = the field was never written. */
export function isAutoMode(value: unknown): boolean | undefined {
  const text = String(value ?? '').trim().toLowerCase();
  if (text === '0' || text === 'auto') return true;
  if (text === '1' || text === 'manual') return false;
  return undefined;
}

/** The device code to write for a mode: `0` = Auto, `1` = Manual. */
export function autoManualCode(isAuto: boolean): '0' | '1' {
  return isAuto ? '0' : '1';
}
