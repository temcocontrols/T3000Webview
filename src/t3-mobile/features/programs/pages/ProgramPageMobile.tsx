/**
 * ProgramPageMobile — `/t3000/programs/:index`, built like the schedule page:
 * a head card, Labels, Control (Status ON/OFF and Auto/Manual switches — they
 * write straight to the device), a read-only card of the program's own numbers,
 * a note that the code lives on the PC, and the sticky Cancel/Save bar.
 */

import React, { useCallback, useEffect, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { useProgramsPage } from '@t3-shared/features/programs/hooks/useProgramsPage';
import {
  executionTimeText,
  programIndexOf,
  programIsOn,
} from '@t3-shared/features/programs/services/programApi';
import type { ProgramPoint } from '@t3-shared/features/programs/types/program.types';
import { autoManualCode, isAutoMode } from '@t3-shared/utils/autoManual';
import { useMobilePage } from '../../../layout/MobilePageContext';

interface ProgramDetailProps {
  index: number;
  row: ProgramPoint;
  onUpdate: (
    index: number,
    change: { programLabel?: string; autoManual?: number; programStatus?: number },
    optimistic: Partial<ProgramPoint>
  ) => Promise<boolean>;
}

const ProgramDetail: React.FC<ProgramDetailProps> = ({ index, row, onUpdate }) => {
  const navigate = useNavigate();
  const id = row.programId || `PRG${index + 1}`;
  const on = programIsOn(row.programStatus);
  const manual = isAutoMode(row.autoManual) === false;

  const currentLabel = String(row.programLabel ?? '');
  const [labelDraft, setLabelDraft] = useState(currentLabel);
  const [saving, setSaving] = useState(false);
  const [busyField, setBusyField] = useState<string | null>(null);

  useEffect(() => setLabelDraft(currentLabel), [currentLabel]);

  useMobilePage({
    title: 'Program',
    subtitle: `${id} · ${on ? 'ON' : 'OFF'} · ${manual ? 'manual' : 'auto'}`,
    backTo: '/t3000/programs',
  });

  const write = useCallback(
    async (
      field: string,
      change: { programLabel?: string; autoManual?: number; programStatus?: number },
      optimistic: Partial<ProgramPoint>
    ) => {
      setBusyField(field);
      await onUpdate(index, change, optimistic);
      setBusyField(null);
    },
    [index, onUpdate]
  );

  const handleSave = async () => {
    if (labelDraft === currentLabel) {
      navigate('/t3000/programs');
      return;
    }
    setSaving(true);
    await onUpdate(index, { programLabel: labelDraft }, { programLabel: labelDraft });
    setSaving(false);
    navigate('/t3000/programs');
  };

  const runTime = executionTimeText(row.programPointer) || '—';

  return (
    <>
      <section className="card">
        <div className="point-head">
          <div className="n">
            <span className="k">
              {id} · {currentLabel || row.programList || 'Program'}
            </span>
            <span className="v">{on ? 'ON' : 'OFF'}</span>
            <span className="s">{on ? 'running' : 'stopped'} · {runTime}</span>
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
            Full label
            <input value={labelDraft} onChange={(event) => setLabelDraft(event.target.value)} />
          </label>
        </div>
      </section>

      <div className="section-head">
        <h2>Control</h2>
      </div>
      <section className="card">
        <div className="kv">
          <span className="k">Status (ON = running)</span>
          <button
            type="button"
            className="switch"
            role="switch"
            aria-checked={on}
            aria-label="Program status"
            disabled={busyField === 'programStatus'}
            onClick={() =>
              void write(
                'programStatus',
                { programStatus: on ? 0 : 1 },
                { programStatus: on ? 'OFF' : 'ON' }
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
      </section>

      <div className="section-head">
        <h2>Program</h2>
      </div>
      <section className="card">
        <div className="kv">
          <span className="k">Size</span>
          <span className="v">{row.programSize ? `${row.programSize} bytes` : '—'}</span>
        </div>
        <div className="kv">
          <span className="k">Execution time</span>
          <span className="v">{runTime}</span>
        </div>
        <div className="kv">
          <span className="k">Switch node</span>
          <span className="v">{row.switchNode ?? '—'}</span>
        </div>
        <div className="kv">
          <span className="k">Label</span>
          <span className="v">{row.programList ?? '—'}</span>
        </div>
      </section>

      <div className="section-head">
        <h2>Code</h2>
      </div>
      <div className="hint">
        The program code is edited in T3000 on a computer — open Programs there for this panel.
      </div>

      <div className="form-actions">
        <button type="button" className="btn" onClick={() => navigate('/t3000/programs')}>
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
  useMobilePage({ title: 'Program', backTo: '/t3000/programs' });
  if (loading) {
    return (
      <div className="empty">
        <div className="muted">Loading program...</div>
      </div>
    );
  }
  return (
    <div className="empty">
      <div>
        <b>Program not found</b>
      </div>
      <div className="muted">{error || 'The panel did not return this program.'}</div>
    </div>
  );
};

export const ProgramPageMobile: React.FC = () => {
  const { index } = useParams();
  const numeric = Number(index);
  const { programs, loading, error, updateProgram } = useProgramsPage();

  const row = programs.find((item) => programIndexOf(item.programId) === numeric);

  if (!row) return <Missing loading={loading} error={error} />;

  return <ProgramDetail index={numeric} row={row} onUpdate={updateProgram} />;
};
