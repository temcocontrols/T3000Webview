/**
 * SchedulePageMobile — `/t3000/schedules/:index`, built like the point page:
 * a head card, a Labels card, a Control card of switches (they write straight
 * to the device), the holiday picks, a note that the weekly times live on the
 * PC, and the sticky Cancel/Save bar (the bar saves the labels).
 */

import React, { useCallback, useEffect, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { useSchedulesPage } from '@t3-shared/features/schedules/hooks/useSchedulesPage';
import {
  holidayLabel,
  holidayNumber,
  onOffText,
  scheduleIndexOf,
} from '@t3-shared/features/schedules/services/scheduleApi';
import type { SchedulePoint } from '@t3-shared/features/schedules/types/schedule.types';
import { autoManualCode, isAutoMode } from '@t3-shared/utils/autoManual';
import { useMobilePage } from '../../../layout/MobilePageContext';

const HOLIDAY_OPTIONS = [0, 1, 2, 3, 4];

interface ScheduleDetailProps {
  index: number;
  row: SchedulePoint;
  onUpdate: (index: number, payload: Record<string, string | number>, optimistic: Partial<SchedulePoint>) => Promise<boolean>;
}

const ScheduleDetail: React.FC<ScheduleDetailProps> = ({ index, row, onUpdate }) => {
  const navigate = useNavigate();
  const id = row.scheduleId || `SCH${index + 1}`;
  const on = onOffText(row.outputField) === 'ON';
  const manual = isAutoMode(row.autoManual) === false;
  const stateOne = onOffText(row.status1) === 'ON';
  const stateTwo = onOffText(row.status2) === 'ON';

  const currentDescription = String(row.description ?? '');
  const currentLabel = String(row.label ?? '');
  const [descriptionDraft, setDescriptionDraft] = useState(currentDescription);
  const [labelDraft, setLabelDraft] = useState(currentLabel);
  const [saving, setSaving] = useState(false);
  const [busyField, setBusyField] = useState<string | null>(null);

  useEffect(() => setDescriptionDraft(currentDescription), [currentDescription]);
  useEffect(() => setLabelDraft(currentLabel), [currentLabel]);

  useMobilePage({
    title: 'Schedule',
    subtitle: `${id} · ${on ? 'ON' : 'OFF'} · ${manual ? 'manual' : 'auto'}`,
    backTo: '/t3000/schedules',
  });

  const write = useCallback(
    async (field: string, payload: Record<string, string | number>, optimistic: Partial<SchedulePoint>) => {
      setBusyField(field);
      await onUpdate(index, payload, optimistic);
      setBusyField(null);
    },
    [index, onUpdate]
  );

  const handleSave = async () => {
    const patches: Array<[Record<string, string | number>, Partial<SchedulePoint>]> = [];
    if (descriptionDraft !== currentDescription) {
      patches.push([{ description: descriptionDraft }, { description: descriptionDraft }]);
    }
    if (labelDraft !== currentLabel) {
      patches.push([{ label: labelDraft }, { label: labelDraft }]);
    }
    if (!patches.length) {
      navigate('/t3000/schedules');
      return;
    }
    setSaving(true);
    for (const [payload, optimistic] of patches) {
      const ok = await onUpdate(index, payload, optimistic);
      if (!ok) break;
    }
    setSaving(false);
    navigate('/t3000/schedules');
  };

  return (
    <>
      <section className="card">
        <div className="point-head">
          <div className="n">
            <span className="k">
              {id} · {currentDescription || currentLabel || 'Schedule'}
            </span>
            <span className="v">{on ? 'ON' : 'OFF'}</span>
            <span className="s">
              {currentLabel || 'No label'} · weekly schedule
            </span>
          </div>
          <span className={manual ? 'pill warn' : 'pill ok'}>{manual ? 'Manual' : 'Auto'}</span>
        </div>
      </section>

      <div className="section-head">
        <h2>Labels</h2>
      </div>
      <section className="card">
        <div className="form">
          <label>
            Short label
            <input
              value={labelDraft}
              onChange={(event) => setLabelDraft(event.target.value.toUpperCase())}
              maxLength={16}
              autoCapitalize="characters"
            />
          </label>
          <label>
            Full label
            <input value={descriptionDraft} onChange={(event) => setDescriptionDraft(event.target.value)} />
          </label>
        </div>
      </section>

      <div className="section-head">
        <h2>Control</h2>
      </div>
      <section className="card">
        <div className="kv">
          <span className="k">Output</span>
          <button
            type="button"
            className="switch"
            role="switch"
            aria-checked={on}
            aria-label="Schedule output"
            disabled={busyField === 'outputField'}
            onClick={() =>
              void write(
                'outputField',
                { outputField: on ? 0 : 1 },
                { outputField: on ? '0' : '1' }
              )
            }
          />
        </div>
        <div className="kv">
          <span className="k">Auto / Manual</span>
          <button
            type="button"
            className="switch"
            role="switch"
            aria-checked={manual}
            aria-label="Manual mode"
            disabled={busyField === 'autoManual'}
            onClick={() => {
              const isAuto = isAutoMode(row.autoManual) ?? true;
              const next = autoManualCode(!isAuto);
              void write('autoManual', { autoManual: Number(next) }, { autoManual: next });
            }}
          />
        </div>
        <div className="kv">
          <span className="k">State 1 (holiday)</span>
          <button
            type="button"
            className="switch"
            role="switch"
            aria-checked={stateOne}
            aria-label="Holiday 1 state"
            disabled={busyField === 'status1'}
            onClick={() =>
              void write('status1', { status1: stateOne ? 0 : 1 }, { status1: stateOne ? '0' : '1' })
            }
          />
        </div>
        <div className="kv">
          <span className="k">State 2 (holiday)</span>
          <button
            type="button"
            className="switch"
            role="switch"
            aria-checked={stateTwo}
            aria-label="Holiday 2 state"
            disabled={busyField === 'status2'}
            onClick={() =>
              void write('status2', { status2: stateTwo ? 0 : 1 }, { status2: stateTwo ? '0' : '1' })
            }
          />
        </div>
      </section>

      <div className="section-head">
        <h2>Holidays</h2>
      </div>
      <section className="card">
        <div className="form">
          <label>
            Holiday 1
            <select
              value={holidayNumber(row.holiday1)}
              onChange={(event) => {
                const value = Number(event.target.value) || 0;
                void write('holiday1', { holiday1: value }, { holiday1: holidayLabel(value) });
              }}
            >
              {HOLIDAY_OPTIONS.map((value) => (
                <option key={value} value={value}>
                  {value === 0 ? '(none)' : `AR${value}`}
                </option>
              ))}
            </select>
          </label>
          <label>
            Holiday 2
            <select
              value={holidayNumber(row.holiday2)}
              onChange={(event) => {
                const value = Number(event.target.value) || 0;
                void write('holiday2', { holiday2: value }, { holiday2: holidayLabel(value) });
              }}
            >
              {HOLIDAY_OPTIONS.map((value) => (
                <option key={value} value={value}>
                  {value === 0 ? '(none)' : `AR${value}`}
                </option>
              ))}
            </select>
          </label>
        </div>
      </section>

      <div className="section-head">
        <h2>Weekly times</h2>
      </div>
      <div className="hint">
        Weekly ON/OFF times are edited in T3000 on a computer — open Schedules there for this panel.
      </div>

      <div className="form-actions">
        <button type="button" className="btn" onClick={() => navigate('/t3000/schedules')}>
          Cancel
        </button>
        <button type="button" className="btn primary" onClick={handleSave} disabled={saving}>
          {saving ? 'Saving...' : 'Save'}
        </button>
      </div>
    </>
  );
};

/** Shown while the list loads, or when the index is not in the table. */
const Missing: React.FC<{ loading: boolean; error?: string | null }> = ({ loading, error }) => {
  useMobilePage({ title: 'Schedule', backTo: '/t3000/schedules' });
  if (loading) {
    return (
      <div className="empty">
        <div className="muted">Loading schedule...</div>
      </div>
    );
  }
  return (
    <div className="empty">
      <div>
        <b>Schedule not found</b>
      </div>
      <div className="muted">{error || 'The panel did not return this schedule.'}</div>
    </div>
  );
};

export const SchedulePageMobile: React.FC = () => {
  const { index } = useParams();
  const numeric = Number(index);
  const { schedules, loading, error, updateSchedule } = useSchedulesPage();

  const row = schedules.find((item) => scheduleIndexOf(item.scheduleId) === numeric);

  if (!row) return <Missing loading={loading} error={error} />;

  return <ScheduleDetail index={numeric} row={row} onUpdate={updateSchedule} />;
};
