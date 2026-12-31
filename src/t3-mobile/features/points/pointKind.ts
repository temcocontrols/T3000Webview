/**
 * Shared plumbing for the three point kinds.
 *
 * Inputs, outputs and variables carry the same field names on the wire
 * (`fValue` scaled by 1000, `rangeField`/`range`, `digitalAnalog`, `autoManual`),
 * so one point page and one range page serve all three — the only difference is
 * which list hook fetches the row.
 */

import { getRangeLabel, getUnitSymbol, type PointKind } from '@t3-shared/data/rangeTables';

export type PointKindKey = 'input' | 'output' | 'variable';

export interface PointKindMeta {
  key: PointKindKey;
  /** The range-table kind this page reads (`INPUT` / `OUTPUT` / `VARIABLE`). */
  kind: PointKind;
  /** Short point id prefix used on the device: IN1, OUT1, VAR1. */
  prefix: string;
  /** The list page this point was opened from. */
  listPath: string;
}

export const POINT_KINDS: Record<PointKindKey, PointKindMeta> = {
  input: { key: 'input', kind: 'INPUT', prefix: 'IN', listPath: '/t3000/inputs' },
  output: { key: 'output', kind: 'OUTPUT', prefix: 'OUT', listPath: '/t3000/outputs' },
  variable: { key: 'variable', kind: 'VARIABLE', prefix: 'VAR', listPath: '/t3000/variables' },
};

export const isPointKind = (value: string | undefined): value is PointKindKey =>
  value === 'input' || value === 'output' || value === 'variable';

const EMPTY = '\u2014';

/** The device stores 22.5 degrees as 22500. */
export const formatValue = (fValue?: string): string => {
  if (fValue === undefined || fValue === null || fValue === '') return EMPTY;
  const scaled = parseFloat(fValue) / 1000;
  return Number.isFinite(scaled) ? scaled.toFixed(2) : EMPTY;
};

/** Index of the row inside its list, as a string, for the update call. */
export const pointIndex = (row: Record<string, any>, kind: PointKindKey): string => {
  const raw = row[`${kind}Index`];
  return raw === undefined || raw === null ? '' : String(raw);
};

/** `IN1` / `OUT2` / `VAR3` — the panel counts from one. */
export const pointId = (index: string, kind: PointKindKey): string =>
  `${POINT_KINDS[kind].prefix}${parseInt(index || '0', 10) + 1}`;

export const rangeCode = (row: Record<string, any>): number => {
  const raw = (row.rangeField ?? row.range ?? '0') as string;
  return parseInt(String(raw), 10) || 0;
};

export const digitalAnalogMode = (row: Record<string, any>): 0 | 1 =>
  parseInt(String(row.digitalAnalog ?? '0'), 10) === 1 ? 1 : 0;

export const isManual = (row: Record<string, any>): boolean => String(row.autoManual ?? '0') === '1';

/** The panel stores `Deg.C`; the screens show °C, °F, %, ppm … */
export const unitLabel = (units?: string): string => {
  const raw = String(units ?? '').trim();
  if (!raw) return '';
  if (/^deg\.?\s?c$/i.test(raw)) return '°C';
  if (/^deg\.?\s?f$/i.test(raw)) return '°F';
  if (/^percent$/i.test(raw)) return '%';
  return raw;
};

export const rangeLabelFor = (kind: PointKindKey, row: Record<string, any>): string =>
  getRangeLabel(POINT_KINDS[kind].kind, rangeCode(row), digitalAnalogMode(row));

/**
 * The *Units* cell of a row: the range table's symbol (desktop `getUnitSymbol`) —
 * the device's own `units` column holds a code ("3"), not the text the screens
 * show. Falls back to the raw field when the range names no unit.
 */
export const pointUnit = (kind: PointKindKey, row: Record<string, any>): string => {
  const symbol = getUnitSymbol(POINT_KINDS[kind].kind, rangeCode(row), digitalAnalogMode(row));
  if (symbol && symbol !== '---') return symbol;
  return unitLabel(row.units);
};

/** The point page for a row: it stays inside the list's own route family. */
export const pointPath = (kind: PointKindKey, index: string): string =>
  `${POINT_KINDS[kind].listPath}/${index}`;

/** The range page for a row. */
export const rangePath = (kind: PointKindKey, index: string): string =>
  `${POINT_KINDS[kind].listPath}/${index}/range`;
