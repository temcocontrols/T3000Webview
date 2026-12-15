/**
 * PointPageMobile - `/t3000/inputs/:index` (and the output/variable families).
 *
 * Built like the mock's point.html: a point-head card, a Units card of kv rows
 * (range with a Change link, type, Auto/Manual), a Labels card of form fields,
 * the hint, and the sticky Cancel/Save bar. The reading is not editable there -
 * the mock is explicit about that; labels and range are what the phone writes.
 */

import React, { useEffect, useMemo, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { useMobilePage } from '../../../layout/MobilePageContext';
import { useInputsPage } from '@t3-shared/features/inputs/hooks/useInputsPage';
import { useOutputsPage } from '@t3-shared/features/outputs/hooks/useOutputsPage';
import { useVariablesPage } from '@t3-shared/features/variables/hooks/useVariablesPage';
import {
  POINT_KINDS,
  digitalAnalogMode,
  formatValue,
  isManual,
  pointId,
  rangeLabelFor,
  rangePath,
  unitLabel,
  type PointKindKey,
} from '../pointKind';

export interface PointPatch {
  fullLabel?: string;
  label?: string;
  autoManual?: string;
}

interface PointDetailProps {
  kind: PointKindKey;
  index: string;
  row: Record<string, any>;
  saving: boolean;
  error?: string;
  onSave: (patch: PointPatch) => Promise<void>;
}

const PointDetail: React.FC<PointDetailProps> = ({ kind, index, row, saving, error, onSave }) => {
  const navigate = useNavigate();
  const meta = POINT_KINDS[kind];
  const id = pointId(index, kind);
  const manual = isManual(row);
  const analog = digitalAnalogMode(row) === 1;

  const currentLabel = String(row.fullLabel ?? '');
  const currentShort = String(row.label ?? '');
  const [labelDraft, setLabelDraft] = useState(currentLabel);
  const [shortDraft, setShortDraft] = useState(currentShort);

  useEffect(() => setLabelDraft(currentLabel), [currentLabel]);
  useEffect(() => setShortDraft(currentShort), [currentShort]);

  useMobilePage({
    title: 'Point',
    subtitle: `${id} · ${analog ? 'analog' : 'digital'} · ${manual ? 'manual' : 'auto'}`,
    backTo: meta.listPath,
  });

  const labelsDirty = labelDraft !== currentLabel || shortDraft !== currentShort;

  const handleSave = async () => {
    const patch: PointPatch = {};
    if (shortDraft !== currentShort) patch.label = shortDraft;
    if (labelDraft !== currentLabel) patch.fullLabel = labelDraft;
    if (Object.keys(patch).length) await onSave(patch);
    else navigate(meta.listPath);
  };

  return (
    <>
      {error ? <div className="hint">{error}</div> : null}

      <section className="card">
        <div className="point-head">
          <div className="n">
            <span className="k">
              {id} · {currentLabel || `Point ${index}`}
            </span>
            <span className="v">
              {formatValue(row.fValue)}
              {unitLabel(row.units) ? <small>{unitLabel(row.units)}</small> : null}
            </span>
            <span className="s">
              {rangeLabelFor(kind, row)} · {String(row.status || 'no status')}
            </span>
          </div>
          <span className={manual ? 'pill warn' : 'pill ok'}>{manual ? 'Manual' : 'Auto'}</span>
        </div>
      </section>

      <div className="section-head">
        <h2>Units</h2>
        <button type="button" className="link" onClick={() => navigate(rangePath(kind, index))}>
          Range
        </button>
      </div>
      <section className="card">
        <div className="kv">
          <span className="k">Range &amp; units</span>
          <span className="v">
            {rangeLabelFor(kind, row)} · {unitLabel(row.units) || '—'}{' '}
            <button type="button" className="act" onClick={() => navigate(rangePath(kind, index))}>
              Change
            </button>
          </span>
        </div>
        <div className="kv">
          <span className="k">Type</span>
          <span className="v">{analog ? 'Analog' : 'Digital'}</span>
        </div>
        <div className="kv">
          <span className="k">Filter</span>
          <span className="v">{String(row.filterField ?? '0')}</span>
        </div>
        <div className="kv">
          <span className="k">Auto / Manual</span>
          <button
            type="button"
            className="switch"
            role="switch"
            aria-checked={manual}
            aria-label="Manual mode"
            onClick={() => onSave({ autoManual: manual ? '0' : '1' })}
          />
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
              value={shortDraft}
              onChange={(event) => setShortDraft(event.target.value.toUpperCase())}
              maxLength={8}
              autoCapitalize="characters"
            />
          </label>
          <label>
            Full label
            <input value={labelDraft} onChange={(event) => setLabelDraft(event.target.value)} />
          </label>
        </div>
      </section>

      <div className="hint">
        On / Manual (1) stops the program writing this point; Off / Auto (0) lets it. Labels and range are
        written to the panel - the reading itself is not editable.
      </div>

      <div className="form-actions">
        <button type="button" className="btn" onClick={() => navigate(meta.listPath)}>
          Cancel
        </button>
        <button type="button" className="btn primary" onClick={handleSave} disabled={saving}>
          {saving ? 'Saving...' : 'Save'}
        </button>
      </div>
    </>
  );
};

interface KindPageProps {
  index: string;
}

const InputPointPage: React.FC<KindPageProps> = ({ index }) => {
  const { inputs, loading, error, updateInputField } = useInputsPage();
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string>();
  const row = useMemo(() => inputs.find((item) => String(item.inputIndex) === index), [inputs, index]);

  const save = async (patch: PointPatch) => {
    if (!row) return;
    setSaving(true);
    setSaveError(undefined);
    try {
      let working = row;
      for (const [field, value] of Object.entries(patch)) {
        await updateInputField(index, field, value, working);
        working = { ...working, [field]: value } as typeof working;
      }
    } catch (caught) {
      setSaveError(caught instanceof Error ? caught.message : 'Could not write to the device');
    } finally {
      setSaving(false);
    }
  };

  if (!row) return <Missing loading={loading} error={error} kind="input" />;
  return <PointDetail kind="input" index={index} row={row} saving={saving} error={saveError} onSave={save} />;
};

const OutputPointPage: React.FC<KindPageProps> = ({ index }) => {
  const { outputs, loading, error, updateOutputField } = useOutputsPage();
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string>();
  const row = useMemo(() => outputs.find((item) => String(item.outputIndex) === index), [outputs, index]);

  const save = async (patch: PointPatch) => {
    if (!row) return;
    setSaving(true);
    setSaveError(undefined);
    try {
      let working = row;
      for (const [field, value] of Object.entries(patch)) {
        await updateOutputField(index, field, value, working);
        working = { ...working, [field]: value } as typeof working;
      }
    } catch (caught) {
      setSaveError(caught instanceof Error ? caught.message : 'Could not write to the device');
    } finally {
      setSaving(false);
    }
  };

  if (!row) return <Missing loading={loading} error={error} kind="output" />;
  return <PointDetail kind="output" index={index} row={row} saving={saving} error={saveError} onSave={save} />;
};

const VariablePointPage: React.FC<KindPageProps> = ({ index }) => {
  const { variables, loading, error, updateVariableField } = useVariablesPage();
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string>();
  const row = useMemo(
    () => variables.find((item) => String(item.variableIndex) === index),
    [variables, index],
  );

  const save = async (patch: PointPatch) => {
    if (!row) return;
    setSaving(true);
    setSaveError(undefined);
    try {
      let working = row;
      for (const [field, value] of Object.entries(patch)) {
        await updateVariableField(index, field, value, working);
        working = { ...working, [field]: value } as typeof working;
      }
    } catch (caught) {
      setSaveError(caught instanceof Error ? caught.message : 'Could not write to the device');
    } finally {
      setSaving(false);
    }
  };

  if (!row) return <Missing loading={loading} error={error} kind="variable" />;
  return (
    <PointDetail kind="variable" index={index} row={row} saving={saving} error={saveError} onSave={save} />
  );
};

const Missing: React.FC<{ loading: boolean; error?: string; kind: PointKindKey }> = ({
  loading,
  error,
  kind,
}) => {
  useMobilePage({ title: 'Point', backTo: POINT_KINDS[kind].listPath });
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

export const PointPageMobile: React.FC<{ kind: PointKindKey }> = ({ kind }) => {
  const { index } = useParams<{ index: string }>();

  if (index === undefined) {
    return (
      <div className="empty">
        <div>
          <b>Unknown point</b>
        </div>
        <div className="muted">Open a point from the Inputs, Outputs or Variables list.</div>
      </div>
    );
  }

  if (kind === 'input') return <InputPointPage index={index} />;
  if (kind === 'output') return <OutputPointPage index={index} />;
  return <VariablePointPage index={index} />;
};
