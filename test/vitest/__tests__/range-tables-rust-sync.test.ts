/**
 * The front-end range tables and the MCP server's copy must agree.
 *
 * `src/shared/data/rangeTables.ts` is what the point grids, the range pickers, the
 * mobile pages and the EEZ parameter grid read; `api/src/mcp/range_tables.rs` is
 * what decides the `range` / `units` text an MCP agent sees and whether a
 * `range_code` write is accepted. They are hand-written on both sides, so this
 * test parses the Rust table and compares it arm for arm with the TS table.
 *
 * Customer report Q13 (§ Part 3 of
 * `T3Copilot/Requirement/2026/2611/ai-mcp-feedback/new-feedback-walkthrough.md`)
 * is exactly this failure mode: the two interfaces disagreed about a unit code.
 */
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  DIGITAL_RANGES,
  INPUT_ANALOG_RANGES,
  OUTPUT_ANALOG_RANGES,
  VARIABLE_ANALOG_RANGES,
  type RangeOption,
} from '@t3-shared/data/rangeTables';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const RUST_PATH = path.resolve(HERE, '../../../api/src/mcp/range_tables.rs');

/**
 * The `code => …` arms of one `fn` in `range_tables.rs`, as `code → [text, unit]`.
 * Single-string arms (`digital_label`, `variable_analog_label`, …) yield the label
 * twice where the server returns it as both range and units, and `''` where it
 * returns no unit text — mirroring `range_text()`.
 */
function rustArms(fnName: string, unitMode: 'from-tuple' | 'label' | 'none'): Map<number, string[]> {
  const source = readFileSync(RUST_PATH, 'utf8');
  const start = source.indexOf(`fn ${fnName}(`);
  if (start < 0) {
    throw new Error(`${fnName} not found in ${RUST_PATH}`);
  }
  const end = source.indexOf('\n}', start);
  const body = source.slice(start, end);

  const arms = new Map<number, string[]>();

  const tupleRe = /(\d+)(?:\.\.=(\d+))?\s*=>\s*\(\s*"([^"]*)"\s*,\s*"([^"]*)"\s*\)/g;
  for (const match of body.matchAll(tupleRe)) {
    const [, from, to, rangeText, unitText] = match;
    const unit = unitMode === 'from-tuple' ? unitText : rangeText;
    for (let code = Number(from); code <= Number(to ?? from); code++) {
      arms.set(code, [rangeText, unit]);
    }
  }

  const plainRe = /(\d+)(?:\.\.=(\d+))?\s*=>\s*"([^"]*)"/g;
  for (const match of body.matchAll(plainRe)) {
    const [, from, to, label] = match;
    const unit = unitMode === 'none' ? '' : label;
    for (let code = Number(from); code <= Number(to ?? from); code++) {
      arms.set(code, [label, unit]);
    }
  }

  return arms;
}

/** `code → [label, unit]` from a TS table, with the server's own unit convention. */
function tsArms(table: RangeOption[], unitMode: 'unit' | 'label' | 'none'): Map<number, string[]> {
  return new Map(
    table.map((option) => [
      option.value,
      [option.label, unitMode === 'label' ? option.label : unitMode === 'none' ? '' : option.unit ?? ''],
    ]),
  );
}

function expectSameTable(fnName: string, table: RangeOption[], unitMode: 'unit' | 'label' | 'none') {
  const rust = rustArms(fnName, unitMode === 'unit' ? 'from-tuple' : unitMode === 'label' ? 'label' : 'none');
  const ts = tsArms(table, unitMode);

  // Codes only one side knows would silently disagree on every unlisted code.
  expect([...rust.keys()].sort((a, b) => a - b)).toEqual([...ts.keys()].sort((a, b) => a - b));

  for (const [code, texts] of ts) {
    expect({ code, texts: rust.get(code) }).toEqual({ code, texts });
  }
}

describe('range tables — front-end and MCP server agree', () => {
  it('input sensor types (0–39)', () => {
    expectSameTable('input_analog', INPUT_ANALOG_RANGES, 'unit');
  });

  it('digital states (0–30, 101–104)', () => {
    expectSameTable('digital_label', DIGITAL_RANGES, 'none');
  });

  it('variable engineering units (0–33)', () => {
    expectSameTable('variable_analog_label', VARIABLE_ANALOG_RANGES, 'label');
  });

  it('output ranges (0–8)', () => {
    expectSameTable('output_analog_label', OUTPUT_ANALOG_RANGES, 'label');
  });

  it('an unknown code stays unknown on both sides', () => {
    // The customer's VAR with range code 55 must not be given an invented name.
    expect(INPUT_ANALOG_RANGES.some((r) => r.value === 55)).toBe(false);
    expect(rustArms('input_analog', 'from-tuple').has(55)).toBe(false);
  });
});
