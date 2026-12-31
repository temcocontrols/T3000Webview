/**
 * Shared Schedule Types
 * Used by both Desktop and Mobile versions.
 *
 * One row of the schedule table
 * (GET /api/t3_device/devices/:sn/schedules — camelCase of the Rust entity).
 */
export interface SchedulePoint {
  serialNumber: number;
  /** "SCH1" … "SCH8"; the device index is the number minus one. */
  scheduleId?: string;
  /** Full Label (C++ description). */
  description?: string;
  label?: string;
  autoManual?: string;
  /** C++ `value` 0/1 — the schedule's own state. */
  outputField?: string;
  /** Holiday label shown for override_1 ("AR1" … "AR4", empty = none). */
  holiday1?: string;
  /** C++ override_1_value 0/1. */
  status1?: string;
  holiday2?: string;
  status2?: string;
}
