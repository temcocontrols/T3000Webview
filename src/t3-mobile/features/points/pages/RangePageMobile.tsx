/**
 * RangePageMobile - `/t3000/inputs/:index/range` (and the output/variable families).
 *
 * Built like the mock's range.html: a gradient summary card (name, category,
 * stored code, shown number, number stepper), a sticky Digital/Analog tab strip,
 * a search, the grouped option list, and the sticky Cancel/Save bar.
 *
 * Two things follow the mock rather than the raw tables:
 *   - the list shows the panel's numbers (analog code + 30), not the stored code;
 *   - a temperature pair (Deg.C / Deg.F) is one row reading "33 · 34".
 */

import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { getRangeOptions, type RangeOption } from '@t3-shared/data/rangeTables';
import { useMobilePage } from '../../../layout/MobilePageContext';
import { MobileIcon } from '../../../components/MobileIcon/MobileIcon';
import { useInputsPage } from '@t3-shared/features/inputs/hooks/useInputsPage';
import { useOutputsPage } from '@t3-shared/features/outputs/hooks/useOutputsPage';
import { useVariablesPage } from '@t3-shared/features/variables/hooks/useVariablesPage';
import {
  POINT_KINDS,
  digitalAnalogMode,
  pointId,
  pointPath,
  rangeCode,
  rangeLabelFor,
  type PointKindKey,
} from '../pointKind';

type Mode = 0 | 1;

interface RangeRow {
  code: number;
  label: string;
  category?: string;
  unit?: string;
  /** Panel numbers for this row - one, or two for a °C/°F pair. */
  shown: number[];
}

const isCelsius = (unit?: string) => /(deg\.?\s?c|°c)$/i.test(String(unit || '').trim());
const isFahrenheit = (unit?: string) => /(deg\.?\s?f|°f)$/i.test(String(unit || '').trim());

const unitText = (unit?: string): string => {
  if (!unit) return '';
  if (isCelsius(unit)) return '°C';
  if (isFahrenheit(unit)) return '°F';
  return unit;
};

/** Analog codes are shown 30 higher on the panel (3 -> 33), exactly as the PC does. */
const shownNumber = (code: number, mode: Mode): number => (mode === 1 ? code + 30 : code);

const buildRows = (options: RangeOption[], mode: Mode): RangeRow[] => {
  const rows: RangeRow[] = [];
  for (let i = 0; i < options.length; i++) {
    const option = options[i];
    const next = options[i + 1];
    // The panel stores a temperature sensor as a °C/°F pair of consecutive codes;
    // the mock shows it as one row ("10K Type2 · 33 · 34"), so merge them.
    const paired =
      next && next.value === option.value + 1 && isCelsius(option.unit) && isFahrenheit(next.unit);
    if (paired) {
      rows.push({
        code: option.value,
        label: option.label,
        category: option.category,
        unit: '°C',
        shown: [shownNumber(option.value, mode), shownNumber(next.value, mode)],
      });
      i += 1;
    } else {
      rows.push({
        code: option.value,
        label: option.label,
        category: option.category,
        unit: option.unit,
        shown: [shownNumber(option.value, mode)],
      });
    }
  }
  return rows;
};

interface RangePickerProps {
  kind: PointKindKey;
  index: string;
  row: Record<string, any>;
  saving: boolean;
  error?: string;
  onSave: (code: number, mode: Mode) => Promise<void>;
}

const RangePicker: React.FC<RangePickerProps> = ({ kind, index, row, saving, error, onSave }) => {
  const navigate = useNavigate();
  const meta = POINT_KINDS[kind];
  const id = pointId(index, kind);

  const [mode, setMode] = useState<Mode>(digitalAnalogMode(row));
  const [code, setCode] = useState<number>(rangeCode(row));
  const [search, setSearch] = useState('');

  const digitalCount = useMemo(
    () => buildRows(getRangeOptions(meta.kind, 0), 0).length,
    [meta.kind],
  );
  const analogCount = useMemo(
    () => buildRows(getRangeOptions(meta.kind, 1), 1).length,
    [meta.kind],
  );

  const rows = useMemo(() => buildRows(getRangeOptions(meta.kind, mode), mode), [meta.kind, mode]);
  const selected = rows.find((item) => item.code === code || item.shown.includes(code));
  const position = rows.findIndex((item) => item.code === code);

  // A code that is not in the table on screen is not a selection.
  useEffect(() => {
    if (!rows.length) return;
    if (!rows.some((item) => item.code === code || item.shown.includes(code))) setCode(rows[0].code);
  }, [rows, code]);

  // Open the list at the range the point is on, not at code 0.
  const selectedRef = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    selectedRef.current?.scrollIntoView({ block: 'center' });
  }, [mode]);

  useMobilePage({
    title: 'Range & units',
    subtitle: `${id} · ${rangeLabelFor(kind, row)}`,
    backTo: pointPath(kind, index),
  });

  const visible = useMemo(() => {
    const needle = search.trim().toLowerCase();
    if (!needle) return rows;
    return rows.filter(
      (item) =>
        item.label.toLowerCase().includes(needle) ||
        item.shown.some((number) => String(number) === needle),
    );
  }, [rows, search]);

  // Group in table order so the sticky headers read like the panel's own tables.
  const groups = useMemo(() => {
    const out: Array<{ name: string; items: RangeRow[] }> = [];
    visible.forEach((item) => {
      const name = item.category || 'Ranges';
      const last = out[out.length - 1];
      if (last && last.name === name) last.items.push(item);
      else out.push({ name, items: [item] });
    });
    return out;
  }, [visible]);

  const walk = (direction: 1 | -1) => {
    const next = rows[position + direction];
    if (next) setCode(next.code);
  };

  return (
    <>
      {error ? <div className="hint">{error}</div> : null}

      <section className="card rp-head">
        <div className="rp-top">
          <span className="rp-label">Selected range</span>
          <span className="rp-flags">
            {unitText(selected?.unit) ? <span className="pill neutral">{unitText(selected?.unit)}</span> : null}
            <span className="pill info">{mode === 1 ? 'Analog' : 'Digital'}</span>
          </span>
        </div>

        <b className="rp-name">{selected ? selected.label : 'No range with this code'}</b>
        <span className="rp-cat">
          {selected?.category || (mode === 1 ? 'Analog ranges' : 'Digital ranges')}
        </span>

        <div className="rp-stats">
          <div>
            <span className="k">Stored code</span>
            <span className="v">{code}</span>
          </div>
          <div>
            <span className="k">Shown number</span>
            <span className="v">{shownNumber(code, mode)}</span>
          </div>
        </div>

        <div className="rp-num">
          <span>Range number</span>
          <div className="stepper">
            <button type="button" onClick={() => walk(-1)} disabled={position <= 0} aria-label="Previous range">
              −
            </button>
            <input
              type="number"
              inputMode="numeric"
              min={0}
              max={104}
              value={Number.isFinite(code) ? code : ''}
              onChange={(event) => setCode(parseInt(event.target.value || '0', 10))}
              aria-label="Range number"
            />
            <button
              type="button"
              onClick={() => walk(1)}
              disabled={position < 0 || position >= rows.length - 1}
              aria-label="Next range"
            >
              +
            </button>
          </div>
        </div>
      </section>

      <div className="tabstrip sticky" role="tablist" aria-label="Range type">
        <button
          type="button"
          role="tab"
          className="tab-btn"
          aria-selected={mode === 0}
          onClick={() => mode !== 0 && setMode(0)}
        >
          Digital · {digitalCount}
        </button>
        <button
          type="button"
          role="tab"
          className="tab-btn"
          aria-selected={mode === 1}
          onClick={() => mode !== 1 && setMode(1)}
        >
          Analog · {analogCount}
        </button>
      </div>

      <label className="search">
        <MobileIcon name="search" size={16} />
        <input
          type="search"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder="Search name or number"
          aria-label="Search name or number"
        />
      </label>

      <section className="card card-list">
        <div className="opt-list">
          {groups.length === 0 ? (
            <div className="empty">
              <div className="muted">No range matches "{search}".</div>
            </div>
          ) : (
            groups.map((group) => (
              <React.Fragment key={group.name}>
                <div className="opt-group">
                  {group.name} <span className="n">{group.items.length}</span>
                </div>
                {group.items.map((item) => (
                  <button
                    key={`${item.code}-${item.label}`}
                    type="button"
                    ref={item.code === code ? selectedRef : undefined}
                    className="opt"
                    aria-selected={item.code === code}
                    onClick={() => setCode(item.code)}
                  >
                    <span className="mark" />
                    <span className="nm">{item.label}</span>
                    <span className="cd">{item.shown.join(' · ')}</span>
                  </button>
                ))}
              </React.Fragment>
            ))
          )}
        </div>
      </section>

      <div className="form-actions">
        <button type="button" className="btn" onClick={() => navigate(pointPath(kind, index))}>
          Cancel
        </button>
        <button
          type="button"
          className="btn primary"
          disabled={!selected || saving}
          onClick={() => onSave(code, mode)}
        >
          {saving ? 'Saving...' : `Apply · ${shownNumber(code, mode)}`}
        </button>
      </div>
    </>
  );
};

const Missing: React.FC<{ loading: boolean; error?: string; kind: PointKindKey }> = ({ loading, error, kind }) => {
  useMobilePage({ title: 'Range & units', backTo: POINT_KINDS[kind].listPath });
  if (loading) {
    return (
      <div className="empty">
        <div className="muted">Loading point...</div>
      </div>
    );
  }
  return (
    <div className="empty">
      <div>
        <b>Point not found</b>
      </div>
      <div className="muted">{error || 'Refresh the list and try again.'}</div>
    </div>
  );
};

const InputRangePage: React.FC<{ index: string }> = ({ index }) => {
  const { inputs, loading, error, updateInputField } = useInputsPage();
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string>();
  const row = useMemo(() => inputs.find((item) => String(item.inputIndex) === index), [inputs, index]);

  const save = async (code: number, mode: Mode) => {
    if (!row) return;
    setSaving(true);
    setSaveError(undefined);
    try {
      await updateInputField(index, 'range', String(code), { ...row, digitalAnalog: String(mode) });
    } catch (caught) {
      setSaveError(caught instanceof Error ? caught.message : 'Could not write the range');
    } finally {
      setSaving(false);
    }
  };

  if (!row) return <Missing loading={loading} error={error} kind="input" />;
  return <RangePicker kind="input" index={index} row={row} saving={saving} error={saveError} onSave={save} />;
};

const OutputRangePage: React.FC<{ index: string }> = ({ index }) => {
  const { outputs, loading, error, updateOutputField } = useOutputsPage();
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string>();
  const row = useMemo(() => outputs.find((item) => String(item.outputIndex) === index), [outputs, index]);

  const save = async (code: number, mode: Mode) => {
    if (!row) return;
    setSaving(true);
    setSaveError(undefined);
    try {
      await updateOutputField(index, 'range', String(code), { ...row, digitalAnalog: String(mode) });
    } catch (caught) {
      setSaveError(caught instanceof Error ? caught.message : 'Could not write the range');
    } finally {
      setSaving(false);
    }
  };

  if (!row) return <Missing loading={loading} error={error} kind="output" />;
  return <RangePicker kind="output" index={index} row={row} saving={saving} error={saveError} onSave={save} />;
};

const VariableRangePage: React.FC<{ index: string }> = ({ index }) => {
  const { variables, loading, error, updateVariableField } = useVariablesPage();
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string>();
  const row = useMemo(
    () => variables.find((item) => String(item.variableIndex) === index),
    [variables, index],
  );

  const save = async (code: number, mode: Mode) => {
    if (!row) return;
    setSaving(true);
    setSaveError(undefined);
    try {
      await updateVariableField(index, 'range', String(code), { ...row, digitalAnalog: String(mode) });
    } catch (caught) {
      setSaveError(caught instanceof Error ? caught.message : 'Could not write the range');
    } finally {
      setSaving(false);
    }
  };

  if (!row) return <Missing loading={loading} error={error} kind="variable" />;
  return (
    <RangePicker kind="variable" index={index} row={row} saving={saving} error={saveError} onSave={save} />
  );
};

export const RangePageMobile: React.FC<{ kind: PointKindKey }> = ({ kind }) => {
  const { index } = useParams<{ index: string }>();

  if (index === undefined) {
    return (
      <div className="empty">
        <div>
          <b>Unknown point</b>
        </div>
        <div className="muted">Open a point first, then change its range.</div>
      </div>
    );
  }

  if (kind === 'input') return <InputRangePage index={index} />;
  if (kind === 'output') return <OutputRangePage index={index} />;
  return <VariableRangePage index={index} />;
};
