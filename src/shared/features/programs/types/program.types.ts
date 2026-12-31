/**
 * Shared Program Types
 * Used by both Desktop and Mobile versions.
 *
 * One row of the program table — the device holds sixteen slots
 * (GET /api/t3_device/devices/:sn/programs → `{ programs: [...] }`).
 */
export interface ProgramPoint {
  serialNumber: number;
  /** "PRG1" … "PRG16"; the device index is the number minus one. */
  programId?: string;
  switchNode?: string;
  /** Full Label. */
  programLabel?: string;
  /** Label column of the desktop grid. */
  programList?: string;
  programSize?: string;
  /** Run time: milliseconds, or 50+ = Endless Loop. */
  programPointer?: string;
  /** "ON" / "OFF" (or 1 / 0). */
  programStatus?: string;
  autoManual?: string;
}
