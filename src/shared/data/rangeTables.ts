/**
 * Range / units tables — the single front-end copy of the firmware's code space.
 *
 * The device stores `Range_Field` and `Units` as numeric codes, and the firmware
 * indexes `Input_Analog_Units_Array` / `Output_Analog_Units_Array` /
 * `Variable_Analog_Units_Array` directly with them, so every analog table here is
 * 0-based. Analog codes overlap the digital states (0–30), which is why the mode
 * is never inferred from the number alone — `inferDigitalAnalog` only answers
 * when exactly one of the two tables defines the code.
 *
 * Server mirror: `api/src/mcp/range_tables.rs` (MCP tool output + write
 * validation). `test/vitest/__tests__/range-tables-rust-sync.test.ts` fails when
 * the two sides disagree, so change both or neither.
 */

export interface RangeOption {
  value: number;
  label: string;
  /** Unit symbol — inputs only; on a variable the label *is* the unit (`°F`). */
  unit?: string;
  category?: string;
}

/** The three point kinds that carry a range. Programs, schedules and holidays have none. */
export type PointKind = 'INPUT' | 'OUTPUT' | 'VARIABLE';

/* NOTE: firmware convention — 0 = Digital, 1 = Analog */
export const BAC_UNITS_DIGITAL = 0;
export const BAC_UNITS_ANALOG = 1;

/**
 * Binary states — shared by inputs, outputs and variables (incl. MSV 101–104).
 * `Digital_Units_Array` in the firmware.
 */
export const DIGITAL_RANGES: RangeOption[] = [
  { value: 0, label: 'Unused', category: 'General' },
  { value: 1, label: 'Off/On', category: 'Standard' },
  { value: 2, label: 'Close/Open', category: 'Standard' },
  { value: 3, label: 'Stop/Start', category: 'Standard' },
  { value: 4, label: 'Disable/Enable', category: 'Standard' },
  { value: 5, label: 'Normal/Alarm', category: 'Standard' },
  { value: 6, label: 'Normal/High', category: 'Standard' },
  { value: 7, label: 'Normal/Low', category: 'Standard' },
  { value: 8, label: 'No/Yes', category: 'Standard' },
  { value: 9, label: 'Cool/Heat', category: 'Standard' },
  { value: 10, label: 'Unoccupy/Occupy', category: 'Standard' },
  { value: 11, label: 'Low/High', category: 'Standard' },
  { value: 12, label: 'On/Off', category: 'Standard' },
  { value: 13, label: 'Open/Close', category: 'Standard' },
  { value: 14, label: 'Start/Stop', category: 'Standard' },
  { value: 15, label: 'Enable/Disable', category: 'Standard' },
  { value: 16, label: 'Alarm/Normal', category: 'Standard' },
  { value: 17, label: 'High/Normal', category: 'Standard' },
  { value: 18, label: 'Low/Normal', category: 'Standard' },
  { value: 19, label: 'Yes/No', category: 'Standard' },
  { value: 20, label: 'Heat/Cool', category: 'Standard' },
  { value: 21, label: 'Occupy/Unoccupy', category: 'Standard' },
  { value: 22, label: 'High/Low', category: 'Standard' },
  { value: 23, label: 'Custom Digital 1', category: 'Custom' },
  { value: 24, label: 'Custom Digital 2', category: 'Custom' },
  { value: 25, label: 'Custom Digital 3', category: 'Custom' },
  { value: 26, label: 'Custom Digital 4', category: 'Custom' },
  { value: 27, label: 'Custom Digital 5', category: 'Custom' },
  { value: 28, label: 'Custom Digital 6', category: 'Custom' },
  { value: 29, label: 'Custom Digital 7', category: 'Custom' },
  { value: 30, label: 'Custom Digital 8', category: 'Custom' },
  { value: 101, label: 'MSV 1', category: 'Multi-State' },
  { value: 102, label: 'MSV 2', category: 'Multi-State' },
  { value: 103, label: 'MSV 3', category: 'Multi-State' },
  { value: 104, label: 'MSV 4', category: 'Multi-State' },
];

/** Same table, under the name the output page and the designer used for it. */
export const OUTPUT_DIGITAL_RANGES = DIGITAL_RANGES;

/**
 * Input sensor types 0–39 (`Input_Analog_Units_Array`): a range text plus the
 * unit symbol the firmware reports for it. 35 and 37–39 are empty slots in the
 * array; 36 is the ±200 A current input — copied from
 * `T3000_Building_Automation_System\T3000\global_define.h:941`.
 */
export const INPUT_ANALOG_RANGES: RangeOption[] = [
  { value: 0, label: 'Unused', unit: '', category: 'General' },
  { value: 1, label: 'Y3K -40 to 150', unit: 'Deg.C', category: 'Temperature' },
  { value: 2, label: 'Y3K -40 to 300', unit: 'Deg.F', category: 'Temperature' },
  { value: 3, label: '10K Type2', unit: 'Deg.C', category: 'Temperature' },
  { value: 4, label: '10K Type2', unit: 'Deg.F', category: 'Temperature' },
  { value: 5, label: 'G3K -40 to 120', unit: 'Deg.C', category: 'Temperature' },
  { value: 6, label: 'G3K -40 to 250', unit: 'Deg.F', category: 'Temperature' },
  { value: 7, label: '10K Type3', unit: 'Deg.C', category: 'Temperature' },
  { value: 8, label: '10K Type3', unit: 'Deg.F', category: 'Temperature' },
  { value: 9, label: 'PT 1K -200 to 300', unit: 'Deg.C', category: 'Temperature' },
  { value: 10, label: 'PT 1K -200 to 570', unit: 'Deg.F', category: 'Temperature' },
  { value: 11, label: '0.0 to 5.0', unit: 'Volts', category: 'Voltage' },
  { value: 12, label: '0.0 to 100', unit: 'Amps', category: 'Current' },
  { value: 13, label: '4 to 20', unit: 'ma', category: 'Current' },
  { value: 14, label: '4 to 20', unit: 'psi', category: 'Pressure' },
  { value: 15, label: 'Pulse Count (Slow 1Hz)', unit: 'counts', category: 'Pulse' },
  { value: 16, label: '0 to 100', unit: '%', category: 'Percentage' },
  { value: 17, label: '0 to 100', unit: '%', category: 'Percentage' },
  { value: 18, label: '0 to 100', unit: '%', category: 'Percentage' },
  { value: 19, label: '0.0 to 10.0', unit: 'Volts', category: 'Voltage' },
  { value: 20, label: 'Table 1', unit: '', category: 'Custom Tables' },
  { value: 21, label: 'Table 2', unit: '', category: 'Custom Tables' },
  { value: 22, label: 'Table 3', unit: '', category: 'Custom Tables' },
  { value: 23, label: 'Table 4', unit: '', category: 'Custom Tables' },
  { value: 24, label: 'Table 5', unit: '', category: 'Custom Tables' },
  { value: 25, label: 'Pulse Count (Fast 100Hz)', unit: 'counts', category: 'Pulse' },
  { value: 26, label: 'Frequency', unit: 'Hz', category: 'Frequency' },
  { value: 27, label: 'Humidity %', unit: '%', category: 'Environmental' },
  { value: 28, label: 'CO2 PPM', unit: 'PPM', category: 'Environmental' },
  { value: 29, label: 'Revolutions Per Minute', unit: 'RPM', category: 'Speed' },
  { value: 30, label: 'TVOC PPB', unit: 'PPB', category: 'Environmental' },
  { value: 31, label: 'ug/m3', unit: 'ug/m3', category: 'Environmental' },
  { value: 32, label: '#/cm3', unit: '#/cm3', category: 'Environmental' },
  { value: 33, label: 'dB', unit: 'dB', category: 'Sound' },
  { value: 34, label: 'Lux', unit: 'Lux', category: 'Light' },
  { value: 35, label: '', unit: '', category: 'Reserved' },
  { value: 36, label: '-200A to 200A', unit: 'A', category: 'Current' },
  { value: 37, label: '', unit: '', category: 'Reserved' },
  { value: 38, label: '', unit: '', category: 'Reserved' },
  { value: 39, label: '', unit: '', category: 'Reserved' },
];

/** Output ranges 0–8 (`Output_Analog_Units_Array`). */
export const OUTPUT_ANALOG_RANGES: RangeOption[] = [
  { value: 0, label: 'Unused' },
  { value: 1, label: '0.0 -> 10   Volts' },
  { value: 2, label: '0.0 -> 100  %Open' },
  { value: 3, label: '4   -> 20   psi' },
  { value: 4, label: '0.0 -> 100  %' },
  { value: 5, label: '0.0 -> 100  %Cls' },
  { value: 6, label: '4   -> 20   ma' },
  { value: 7, label: '0.0 -> 100  PWM' },
  { value: 8, label: '2   -> 10   Volts' },
];

/** Variable engineering units 0–33 (`Variable_Analog_Units_Array`) plus the five
 * custom units at 34–38, which the array does not hold. */
export const VARIABLE_ANALOG_RANGES: RangeOption[] = [
  { value: 0, label: 'Unused' },
  { value: 1, label: '\u00b0C' },
  { value: 2, label: '\u00b0F' },
  { value: 3, label: 'FPM' },
  { value: 4, label: 'Pa' },
  { value: 5, label: 'KPa' },
  { value: 6, label: 'PSI' },
  { value: 7, label: 'inWC' },
  { value: 8, label: 'W' },
  { value: 9, label: 'kW' },
  { value: 10, label: 'kWH' },
  { value: 11, label: 'V' },
  { value: 12, label: 'kV' },
  { value: 13, label: 'A' },
  { value: 14, label: 'mA' },
  { value: 15, label: 'CFM' },
  { value: 16, label: 's' },
  { value: 17, label: 'min' },
  { value: 18, label: 'h' },
  { value: 19, label: 'd' },
  { value: 20, label: 'Time' },
  { value: 21, label: '\u03a9' },
  { value: 22, label: '%' },
  { value: 23, label: '%RH' },
  { value: 24, label: 'PPM' },
  { value: 25, label: 'Counts' },
  { value: 26, label: '%Open' },
  { value: 27, label: 'kg' },
  { value: 28, label: 'L/h' },
  { value: 29, label: 'GPH' },
  { value: 30, label: 'GAL' },
  { value: 31, label: 'CF' },
  { value: 32, label: 'BTU' },
  { value: 33, label: 'm\u00b3/h' },
  // Codes 34-38 are the five custom variable units (`BacnetRange.cpp:1380`, shown
  // as 64-68). Their text lives on the device and is edited in T3000's "custom
  // variable range" dialog, so these labels are placeholders, not device text.
  { value: 34, label: 'Custom 1', category: 'Custom' },
  { value: 35, label: 'Custom 2', category: 'Custom' },
  { value: 36, label: 'Custom 3', category: 'Custom' },
  { value: 37, label: 'Custom 4', category: 'Custom' },
  { value: 38, label: 'Custom 5', category: 'Custom' },
];

/** Analog table per kind — the one place that decides which table a kind reads. */
export const ANALOG_RANGES: Record<PointKind, RangeOption[]> = {
  INPUT: INPUT_ANALOG_RANGES,
  OUTPUT: OUTPUT_ANALOG_RANGES,
  VARIABLE: VARIABLE_ANALOG_RANGES,
};

/** The options a picker shows: the shared digital table, or the kind's analog table. */
export function getRangeOptions(kind: PointKind, digitalAnalog: number): RangeOption[] {
  return digitalAnalog === BAC_UNITS_DIGITAL ? DIGITAL_RANGES : ANALOG_RANGES[kind];
}

/**
 * Codes 0–30 exist in both tables, so the number alone cannot decide the mode.
 * A code that only one table defines (31–39 / 101–104) does decide it.
 */
export function inferDigitalAnalog(kind: PointKind, value: number): number | undefined {
  const inAnalog = ANALOG_RANGES[kind].some(r => r.value === value);
  const inDigital = DIGITAL_RANGES.some(r => r.value === value);
  if (inAnalog && !inDigital) return BAC_UNITS_ANALOG;
  if (inDigital && !inAnalog) return BAC_UNITS_DIGITAL;
  return undefined;
}

/** The *Range* cell: the label of the code, or `'Unknown'` when the table has none. */
export function getRangeLabel(kind: PointKind, value: number, digitalAnalog: number): string {
  const range = getRangeOptions(kind, digitalAnalog).find(r => r.value === value);
  return range ? range.label : 'Unknown';
}

/**
 * The *Units* cell: `'0/1'` for a digital point, the unit symbol for an analog one
 * (on variables the label itself is the unit), and `'---'` when the range names none.
 */
export function getUnitSymbol(kind: PointKind, value: number, digitalAnalog: number): string {
  if (digitalAnalog === BAC_UNITS_DIGITAL) {
    return '0/1';
  }
  const range = ANALOG_RANGES[kind].find(r => r.value === value);
  if (!range) return '---';
  return kind === 'VARIABLE' ? range.label || '---' : range.unit || '---';
}

/**
 * Hardware signal type for an input's range code — the *Type* column of the input grid.
 * Unmapped categories fall back to the thermistor default, as the grid always did.
 */
export function getSignalType(value: number, digitalAnalog: number): string {
  if (digitalAnalog === BAC_UNITS_DIGITAL) {
    return 'Dry Contact';
  }
  const range = INPUT_ANALOG_RANGES.find(r => r.value === value);
  if (!range) return 'Thermistor Dry Contact';

  switch (range.category) {
    case 'Temperature': return 'Thermistor';
    case 'Voltage': return 'Voltage';
    case 'Current': return 'Current';
    case 'Pressure': return 'Pressure';
    case 'Pulse': return 'Pulse';
    case 'Percentage': return 'Percentage';
    case 'Frequency': return 'Frequency';
    case 'Environmental': return 'Environmental';
    case 'Speed': return 'Speed';
    case 'Sound': return 'Sound';
    case 'Light': return 'Light';
    case 'Custom Tables': return 'Custom';
    default: return 'Thermistor Dry Contact';
  }
}
