/**
 * PidLoopPageMobile — `/t3000/pidloops/:index` on a phone: the loop's head card,
 * its Auto/Manual switch and time base (they write straight to the device), the
 * gains and the manual output, and the loop's input / setpoint — all of it
 * editable, written by the Save bar.
 */

import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { usePidLoopsPage } from '@t3-shared/features/pidloops/hooks/usePidLoopsPage';
import type { PointBook, PointInfo } from '@t3-shared/features/pidloops/pidLoopPoints';
import {
  PID_AUTO,
  PID_MANUAL,
  PID_POINT_INPUT,
  PID_POINT_NONE,
  PID_POINT_VARIABLE,
  PID_TIME_HOUR,
  PID_TIME_MIN,
  type PidLoop,
  type PidLoopPatch,
} from '@t3-react/features/pidloops/services/pidLoopService';
import { useMobilePage } from '../../../layout/MobilePageContext';

/** "IN:3" / "VAR:0" — the select value for a loop's point reference. */
const encodePoint = (type: number, number: number): string => {
  if (type === PID_POINT_INPUT) return `IN:${number}`;
  if (type === PID_POINT_VARIABLE) return `VAR:${number}`;
  return '';
};

const decodePoint = (value: string): { type: number; number: number } => {
  if (value.startsWith('IN:')) return { type: PID_POINT_INPUT, number: Number(value.slice(3)) };
  if (value.startsWith('VAR:')) return { type: PID_POINT_VARIABLE, number: Number(value.slice(4)) };
  return { type: PID_POINT_NONE, number: 0 };
};

interface PidLoopDetailProps {
  row: PidLoop;
  book: PointBook;
  panelId: number;
  inputName: string;
  inputUnits: string;
  setpointName: string;
  setpointUnits: string;
  onUpdate: (row: PidLoop, patch: PidLoopPatch, local: Partial<PidLoop>) => Promise<boolean>;
}

const PidLoopDetail: React.FC<PidLoopDetailProps> = ({
  row,
  book,
  panelId,
  inputName,
  inputUnits,
  setpointName,
  setpointUnits,
  onUpdate,
}) => {
  const navigate = useNavigate();
  const slot = `PID ${row.index + 1}`;
  const manual = row.autoManual === PID_MANUAL;

  const current = {
    output: (row.outputValue / 1000).toFixed(1),
    proportional: String(row.proportional),
    integral: String(row.integral),
    differential: (row.differential / 100).toFixed(2),
    bias: String(row.bias),
    setpointValue: (row.setpointValue / 1000).toFixed(1),
  };

  const [outputDraft, setOutputDraft] = useState(current.output);
  const [propDraft, setPropDraft] = useState(current.proportional);
  const [intDraft, setIntDraft] = useState(current.integral);
  const [derDraft, setDerDraft] = useState(current.differential);
  const [biasDraft, setBiasDraft] = useState(current.bias);
  const [setValueDraft, setSetValueDraft] = useState(current.setpointValue);
  const [inputChoice, setInputChoice] = useState(encodePoint(row.inputType, row.inputNumber));
  const [setpointChoice, setSetpointChoice] = useState(
    encodePoint(row.setpointType, row.setpointNumber)
  );
  const [saving, setSaving] = useState(false);
  const [busyField, setBusyField] = useState<string | null>(null);
  const [warning, setWarning] = useState<string | undefined>();

  useEffect(() => setOutputDraft(current.output), [current.output]);
  useEffect(() => setPropDraft(current.proportional), [current.proportional]);
  useEffect(() => setIntDraft(current.integral), [current.integral]);
  useEffect(() => setDerDraft(current.differential), [current.differential]);
  useEffect(() => setBiasDraft(current.bias), [current.bias]);
  useEffect(() => setSetValueDraft(current.setpointValue), [current.setpointValue]);
  useEffect(
    () => setInputChoice(encodePoint(row.inputType, row.inputNumber)),
    [row.inputType, row.inputNumber]
  );
  useEffect(
    () => setSetpointChoice(encodePoint(row.setpointType, row.setpointNumber)),
    [row.setpointType, row.setpointNumber]
  );

  // The device's inputs, then its variables — the points a loop may read.
  const pointOptions = useMemo(() => {
    const list: Array<{ value: string; label: string }> = [{ value: '', label: '(none)' }];
    const add = (map: Map<number, PointInfo>, prefix: 'IN' | 'VAR') => {
      for (const [index, point] of Array.from(map.entries()).sort((a, b) => a[0] - b[0])) {
        const label = (point.label ?? '').trim() || `${prefix}${index + 1}`;
        list.push({ value: `${prefix}:${index}`, label: `${prefix}${index + 1} · ${label}` });
      }
    };
    add(book.inputs, 'IN');
    add(book.variables, 'VAR');
    return list;
  }, [book]);

  useMobilePage({
    title: 'PID loop',
    subtitle: `${slot} · ${manual ? 'manual' : 'auto'} · ${(row.outputValue / 1000).toFixed(1)}%`,
    backTo: '/t3000/pidloops',
  });

  const writeSwitch = useCallback(
    async (field: string, patch: PidLoopPatch, local: Partial<PidLoop>) => {
      setBusyField(field);
      await onUpdate(row, patch, local);
      setBusyField(null);
    },
    [onUpdate, row]
  );

  const parse = (text: string): number | null => {
    const value = Number(String(text).replace(/[^0-9.+\-]/g, ''));
    return Number.isFinite(value) ? value : null;
  };

  /** `null` = unchanged, `false` = rejected (warning set), otherwise the device value. */
  const readNumber = (
    label: string,
    text: string,
    before: string,
    min: number,
    max: number,
    scale: number
  ): number | null | false => {
    if (text.trim() === before) return null;
    const parsed = parse(text);
    if (parsed === null) {
      setWarning(`Please enter a number for ${label}.`);
      return false;
    }
    if (parsed < min || parsed > max) {
      setWarning(`${label} must be between ${min} and ${max}.`);
      return false;
    }
    return Math.round(parsed * scale);
  };

  const handleSave = async () => {
    setWarning(undefined);
    const patches: Array<{ patch: PidLoopPatch; local: Partial<PidLoop> }> = [];

    const outputNext = manual
      ? readNumber('Output', outputDraft, current.output, 0, 100, 1000)
      : null;
    if (outputNext === false) return;
    if (outputNext !== null) {
      patches.push({ patch: { output_value: outputNext }, local: { outputValue: outputNext } });
    }

    const propNext = readNumber('Proportional', propDraft, current.proportional, 0, 255, 1);
    if (propNext === false) return;
    if (propNext !== null) {
      patches.push({ patch: { proportional: propNext }, local: { proportional: propNext } });
    }

    const intNext = readNumber('Integral', intDraft, current.integral, 0, 255, 1);
    if (intNext === false) return;
    if (intNext !== null) {
      patches.push({ patch: { integral: intNext }, local: { integral: intNext } });
    }

    const derNext = readNumber('Derivative', derDraft, current.differential, 0, 2, 100);
    if (derNext === false) return;
    if (derNext !== null) {
      patches.push({ patch: { differential: derNext }, local: { differential: derNext } });
    }

    const biasNext = readNumber('Bias', biasDraft, current.bias, 0, 100, 1);
    if (biasNext === false) return;
    if (biasNext !== null) {
      patches.push({ patch: { bias: biasNext }, local: { bias: biasNext } });
    }

    // Input point: the reference travels with the value of the point it reads,
    // the way the desktop Input column does.
    if (inputChoice !== encodePoint(row.inputType, row.inputNumber)) {
      const picked = decodePoint(inputChoice);
      const point =
        picked.type === PID_POINT_INPUT
          ? book.inputs.get(picked.number)
          : picked.type === PID_POINT_VARIABLE
            ? book.variables.get(picked.number)
            : undefined;
      const inputValue = point?.value ?? 0;
      const panel = picked.type === PID_POINT_NONE ? 0 : panelId;
      patches.push({
        patch: {
          input_panel: panel,
          input_type: picked.type,
          input_number: picked.number,
          input_value: inputValue,
        },
        local: {
          inputPanel: panel,
          inputType: picked.type,
          inputNumber: picked.number,
          inputValue,
        },
      });
    }

    // Setpoint point.
    if (setpointChoice !== encodePoint(row.setpointType, row.setpointNumber)) {
      const picked = decodePoint(setpointChoice);
      const panel = picked.type === PID_POINT_NONE ? 0 : panelId;
      patches.push({
        patch: {
          setpoint_panel: panel,
          setpoint_type: picked.type,
          setpoint_number: picked.number,
        },
        local: {
          setpointPanel: panel,
          setpointType: picked.type,
          setpointNumber: picked.number,
        },
      });
    }

    // Setpoint value (engineering value × 1000, like the desktop "Set V..." cell).
    const setNext = readNumber('Set value', setValueDraft, current.setpointValue, -100000, 100000, 1000);
    if (setNext === false) return;
    if (setNext !== null) {
      patches.push({ patch: { setpoint_value: setNext }, local: { setpointValue: setNext } });
    }

    if (!patches.length) {
      navigate('/t3000/pidloops');
      return;
    }
    setSaving(true);
    for (const step of patches) {
      const written = await onUpdate(row, step.patch, step.local);
      if (!written) break;
    }
    setSaving(false);
    navigate('/t3000/pidloops');
  };

  const actionText = row.action === 0 ? '− (direct)' : '+ (reverse)';

  return (
    <>
      {warning ? (
        <div className="hint" role="status">
          {warning}
        </div>
      ) : null}

      <section className="card">
        <div className="point-head">
          <div className="n">
            <span className="k">
              {slot} · {inputName || 'No input'}
            </span>
            <span className="v">
              {(row.outputValue / 1000).toFixed(1)}
              <small>%</small>
            </span>
            <span className="s">
              {setpointName ? `setpoint ${setpointName}` : 'no setpoint'} ·{' '}
              {(row.setpointValue / 1000).toFixed(1)}
              {setpointUnits ? ` ${setpointUnits}` : ''}
            </span>
          </div>
          <span className={manual ? 'pill warn' : 'pill ok'}>{manual ? 'Manual' : 'Auto'}</span>
        </div>
      </section>

      <div className="section-head">
        <h2>Input &amp; setpoint</h2>
      </div>
      <section className="card">
        <div className="form">
          <label>
            Input point
            <select
              value={inputChoice}
              aria-label="Input point"
              disabled={saving}
              onChange={(event) => setInputChoice(event.target.value)}
            >
              {pointOptions.map((option) => (
                <option key={`in-${option.value}`} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </label>
          <label>
            Setpoint point
            <select
              value={setpointChoice}
              aria-label="Setpoint point"
              disabled={saving}
              onChange={(event) => setSetpointChoice(event.target.value)}
            >
              {pointOptions.map((option) => (
                <option key={`sp-${option.value}`} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </label>
          <label>
            {`Set value${setpointUnits ? ` (${setpointUnits})` : ''}`}
            <input
              type="number"
              inputMode="decimal"
              step="0.1"
              value={setValueDraft}
              disabled={saving}
              onChange={(event) => setSetValueDraft(event.target.value)}
            />
          </label>
        </div>

        <div className="divider" />

        <div className="kv">
          <span className="k">Value</span>
          <span className="v">
            {(row.inputValue / 1000).toFixed(1)}
            {inputUnits ? ` ${inputUnits}` : ''}
          </span>
        </div>
        <div className="kv">
          <span className="k">Action</span>
          <span className="v">{actionText}</span>
        </div>
      </section>

      <div className="section-head">
        <h2>Control</h2>
      </div>
      <section className="card">
        <div className="kv">
          <span className="k">Auto / Manual</span>
          <button
            type="button"
            className="switch"
            role="switch"
            aria-checked={manual}
            aria-label="Manual mode"
            disabled={busyField === 'auto_manual'}
            onClick={() =>
              void writeSwitch(
                'auto_manual',
                { auto_manual: manual ? PID_AUTO : PID_MANUAL },
                { autoManual: manual ? PID_AUTO : PID_MANUAL }
              )
            }
          />
        </div>
        <div className="form">
          <label>
            {manual ? 'Output % (manual)' : 'Output % (switch to Manual to write it)'}
            <input
              type="number"
              inputMode="decimal"
              step="0.1"
              min={0}
              max={100}
              value={outputDraft}
              disabled={!manual || saving}
              onChange={(event) => setOutputDraft(event.target.value)}
            />
          </label>
          <label>
            Time base
            <select
              value={row.timeType === PID_TIME_MIN ? 'min' : 'hour'}
              aria-label="Time base"
              disabled={busyField === 'time_type'}
              onChange={(event) => {
                const next = event.target.value === 'min' ? PID_TIME_MIN : PID_TIME_HOUR;
                void writeSwitch('time_type', { time_type: next }, { timeType: next });
              }}
            >
              <option value="hour">Hour</option>
              <option value="min">Min</option>
            </select>
          </label>
        </div>
      </section>

      <div className="section-head">
        <h2>Tuning</h2>
      </div>
      <section className="card">
        <div className="form">
          <label>
            Proportional
            <input
              type="number"
              inputMode="numeric"
              min={0}
              max={255}
              value={propDraft}
              disabled={saving}
              onChange={(event) => setPropDraft(event.target.value)}
            />
          </label>
          <label>
            Integral
            <input
              type="number"
              inputMode="numeric"
              min={0}
              max={255}
              value={intDraft}
              disabled={saving}
              onChange={(event) => setIntDraft(event.target.value)}
            />
          </label>
          <label>
            Derivative
            <input
              type="number"
              inputMode="decimal"
              step="0.01"
              min={0}
              max={2}
              value={derDraft}
              disabled={saving}
              onChange={(event) => setDerDraft(event.target.value)}
            />
          </label>
          <label>
            Bias
            <input
              type="number"
              inputMode="numeric"
              min={0}
              max={100}
              value={biasDraft}
              disabled={saving}
              onChange={(event) => setBiasDraft(event.target.value)}
            />
          </label>
        </div>
      </section>

      <div className="form-actions">
        <button type="button" className="btn" onClick={() => navigate('/t3000/pidloops')}>
          Cancel
        </button>
        <button type="button" className="btn primary" onClick={handleSave} disabled={saving}>
          {saving ? 'Saving...' : 'Save'}
        </button>
      </div>
    </>
  );
};

/** Shown while the loops load, or when the slot is not on this device. */
const Missing: React.FC<{ loading: boolean; error?: string | null }> = ({ loading, error }) => {
  useMobilePage({ title: 'PID loop', backTo: '/t3000/pidloops' });
  if (loading) {
    return (
      <div className="empty">
        <div className="muted">Loading PID loop...</div>
      </div>
    );
  }
  return (
    <div className="empty">
      <div>
        <b>PID loop not found</b>
      </div>
      <div className="muted">{error || 'The device did not return this loop.'}</div>
    </div>
  );
};

export const PidLoopPageMobile: React.FC = () => {
  const { index } = useParams();
  const numeric = Number(index);
  const { loops, book, selectedDevice, loading, error, pointOf, updateLoop } = usePidLoopsPage();

  const row = loops.find((item) => item.index === numeric);

  if (!row) return <Missing loading={loading} error={error} />;

  const { input, setpoint } = pointOf(row);
  const panelId = selectedDevice ? (selectedDevice.panelNumber ?? selectedDevice.panelId ?? 0) : 0;

  return (
    <PidLoopDetail
      row={row}
      book={book}
      panelId={panelId}
      inputName={input.name}
      inputUnits={input.units}
      setpointName={setpoint.name}
      setpointUnits={setpoint.units}
      onUpdate={(target, patch, local) => updateLoop(target, patch, local)}
    />
  );
};
