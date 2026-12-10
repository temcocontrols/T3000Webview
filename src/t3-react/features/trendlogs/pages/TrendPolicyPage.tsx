/**
 * DEPRECATED: This page is not currently used in the UI.
 * Haystack tag + Brick class management has moved to /t3000/haystack-tags.
 * The route and logic are kept intact for potential future use.
 */
import React, { useEffect, useMemo, useState } from 'react';
import { FilterRegular } from '@fluentui/react-icons';
import {
  Dialog,
  DialogSurface,
  DialogBody,
  DialogTitle,
  DialogContent,
  DialogActions,
  Button,
  Text,
} from '@fluentui/react-components';
import { useDeviceTreeStore } from '../../devices/store/deviceTreeStore';
import { API_BASE_URL } from '../../../config/constants';
import styles from './TrendPolicyPage.module.css';
import LogUtil from '@hvac/Util/LogUtil';

type PointType = 'input' | 'output' | 'variable';
type TabType = 'all' | PointType;
type TagStateFilter = 'all' | 'tagged' | 'untagged';

interface UnifiedPoint {
  key: string;
  serial: number;
  panel: number;
  type: PointType;
  index: string;
  pointLabel: string;
  fullLabel: string;
  digitalAnalog?: string | null;
  units?: string | null;
  fValue?: string | null;
  rangeField?: string | null;
  brickClass?: string | null;
}

const pointTypeEndpoint: Record<PointType, string> = {
  input: 'input-points',
  output: 'output-points',
  variable: 'variable-points',
};

const pointTypeResponseKey: Record<PointType, string> = {
  input: 'input_points',
  output: 'output_points',
  variable: 'variable_points',
};

const labelizeType = (t: PointType) => (t === 'input' ? 'Input' : t === 'output' ? 'Output' : 'Variable');
const ALL_TYPES: PointType[] = ['input', 'output', 'variable'];
const POLICY_STORAGE_KEY = 't3000.trend.policy.state.v2';
const SEMANTIC_TAGS = new Set(['temp', 'humidity', 'pressure', 'flow', 'co2', 'occupancy', 'volt', 'current', 'elec']);
const QUICK_TAGS = ['temp', 'humidity', 'pressure', 'flow', 'co2', 'occupancy', 'zone', 'site', 'equip'];

const HAYSTACK_UNIT_TAGS: Record<string, string[]> = {
  f: ['temp'],
  c: ['temp'],
  '%': ['humidity'],
  ppm: ['co2'],
  v: ['volt', 'elec'],
  a: ['current', 'elec'],
};

const mergeTagLists = (...tagLists: string[][]): string[] => {
  const seen = new Set<string>();
  const merged: string[] = [];

  tagLists.forEach((list) => {
    list.forEach((tag) => {
      const normalizedTag = tag.trim();
      if (!normalizedTag || seen.has(normalizedTag)) {
        return;
      }
      seen.add(normalizedTag);
      merged.push(normalizedTag);
    });
  });

  return merged;
};

const deriveHaystackTagsForPoint = (point: UnifiedPoint): string[] => {
  const tags: string[] = ['point', 'sensor', 'his'];
  const kind = String(point.digitalAnalog ?? '').trim() === '1' ? 'Number' : 'Bool';
  tags.push(`kind:${kind}`);

  const units = String(point.units ?? '').trim();
  if (units) {
    tags.push(`unit:${units}`);
    const unitTags = HAYSTACK_UNIT_TAGS[units.toLowerCase()];
    if (unitTags) {
      tags.push(...unitTags);
    }
  }

  tags.push(`equipRef:dev${point.serial}`);
  return mergeTagLists(tags);
};

interface TrendPolicyPageProps {
  embedded?: boolean;
  onBack?: () => void;
}

export const TrendPolicyPage: React.FC<TrendPolicyPageProps> = (_props) => {
  const { selectedDevice } = useDeviceTreeStore();

  const [selectedDeviceSerials, setSelectedDeviceSerials] = useState<Set<number>>(new Set());
  const [activeTypeTab, setActiveTypeTab] = useState<TabType>('all');
  const [tagStateFilter, setTagStateFilter] = useState<TagStateFilter>('all');

  const [allPoints, setAllPoints] = useState<UnifiedPoint[]>([]);
  const [selectedPointKeys, setSelectedPointKeys] = useState<Set<string>>(new Set());
  const [loadingPoints, setLoadingPoints] = useState(false);

  const [applyTagInput, setApplyTagInput] = useState('');
  const [filterTagInput, setFilterTagInput] = useState('');
  const [pointSearch, setPointSearch] = useState('');
  const [filterTags, setFilterTags] = useState<string[]>([]);
  const [pointTags, setPointTags] = useState<Record<string, string[]>>({});
  const [pointBrickClasses, setPointBrickClasses] = useState<Record<string, string>>({});
  const [statusBar, setStatusBar] = useState<{ type: 'info' | 'success' | 'error'; message: string } | null>(null);
  const [rebuildInProgress, setRebuildInProgress] = useState(false);
  const [loadRevision, setLoadRevision] = useState(0);
  const [confirmDialog, setConfirmDialog] = useState<'clearAll' | 'clearSel' | null>(null);

  useEffect(() => {
    try {
      const savedStateRaw = localStorage.getItem(POLICY_STORAGE_KEY);
      if (savedStateRaw) {
        const parsed = JSON.parse(savedStateRaw);
        setActiveTypeTab(parsed.activeTypeTab === 'input' || parsed.activeTypeTab === 'output' || parsed.activeTypeTab === 'variable' ? parsed.activeTypeTab : 'all');
        setTagStateFilter(parsed.tagStateFilter === 'tagged' || parsed.tagStateFilter === 'untagged' ? parsed.tagStateFilter : 'all');
        setPointSearch(typeof parsed.pointSearch === 'string' ? parsed.pointSearch : '');
        setFilterTags(Array.isArray(parsed.filterTags) ? parsed.filterTags : []);
        setPointTags(parsed.pointTags && typeof parsed.pointTags === 'object' ? parsed.pointTags : {});
      }
    } catch (e) {
      LogUtil.Warn('Failed to restore TrendPolicy state:', e);
    }
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem(
        POLICY_STORAGE_KEY,
        JSON.stringify({
          selectedDeviceSerials: Array.from(selectedDeviceSerials),
          activeTypeTab,
          tagStateFilter,
          pointSearch,
          filterTags,
          pointTags,
        })
      );
    } catch (e) {
      LogUtil.Warn('Failed to persist TrendPolicy state:', e);
    }
  }, [selectedDeviceSerials, activeTypeTab, tagStateFilter, pointSearch, filterTags, pointTags]);

  useEffect(() => {
    if (!selectedDevice?.serialNumber) {
      setSelectedDeviceSerials(new Set());
      return;
    }

    setSelectedDeviceSerials(new Set([selectedDevice.serialNumber]));
  }, [selectedDevice?.serialNumber]);

  const selectedDevices = useMemo(
    () => (selectedDevice ? [selectedDevice] : []),
    [selectedDevice]
  );

  useEffect(() => {
    let cancelled = false;

    const loadPoints = async () => {
      if (selectedDevices.length === 0) {
        setAllPoints([]);
        setSelectedPointKeys(new Set());
        return;
      }

      setLoadingPoints(true);
      try {
        const requests: Array<Promise<UnifiedPoint[]>> = [];

        for (const dev of selectedDevices) {
          for (const type of ALL_TYPES) {
            const url = `${API_BASE_URL}/api/t3_device/devices/${dev.serialNumber}/${pointTypeEndpoint[type]}`;
            requests.push(
              fetch(url)
                .then(res => (res.ok ? res.json() : Promise.resolve([])))
                .then((json: any) => {
                  const rows: any[] = json?.[pointTypeResponseKey[type]] ?? (Array.isArray(json) ? json : []);
                  return (rows as any[]).map((row, idx) => {
                    const index =
                      row.inputIndex ?? row.outputIndex ?? row.variableIndex ?? row.index ?? row.number ?? idx + 1;
                    const pointLabel = row.label ?? row.name ?? `${labelizeType(type)} ${index}`;
                    const fullLabel = row.fullLabel ?? row.description ?? pointLabel;
                    const panel = row.panelId ?? dev.panelId ?? 1;
                    const digitalAnalog = row.digitalAnalog ?? row.digital_analog ?? row.Digital_Analog ?? null;
                    const units = row.units ?? row.Units ?? null;
                    const fValue = row.fValue ?? row.f_value ?? row.FValue ?? null;
                    const rangeField = row.rangeField ?? row.range_field ?? row.Range_Field ?? null;
                    const key = `${dev.serialNumber}:${type}:${index}`;
                    return {
                      key,
                      serial: dev.serialNumber,
                      panel,
                      type,
                      index: String(index),
                      pointLabel: String(pointLabel),
                      fullLabel: String(fullLabel),
                      digitalAnalog: digitalAnalog == null ? null : String(digitalAnalog),
                      units: units == null ? null : String(units),
                      fValue: fValue == null ? null : String(fValue),
                      rangeField: rangeField == null ? null : String(rangeField),
                    } as UnifiedPoint;
                  });
                })
                .catch(() => [])
            );
          }
        }

        const settled = await Promise.all(requests);
        const merged = settled.flat();

        const haystackByPointKey: Record<string, string[]> = {};
        const brickClassByPointKey: Record<string, string> = {};
        try {
          const haystackResponse = await fetch(`${API_BASE_URL}/api/haystack/point-tags/read`, {
            method: 'POST',
            headers: {
              'Content-Type': 'application/json',
            },
            body: JSON.stringify({
              serialNumbers: selectedDevices.map((dev) => String(dev.serialNumber)).join(','),
            }),
          });

          if (haystackResponse.ok) {
            const haystackPayload = await haystackResponse.json();
            const entries: any[] = Array.isArray(haystackPayload?.entries) ? haystackPayload.entries : [];
            entries.forEach((entry) => {
              const sn = Number(entry?.serial_number ?? 0);
              const pt = String(entry?.point_type ?? '').trim().toUpperCase();
              const pi = String(entry?.point_index ?? '').trim();
              const tag = String(entry?.tag_name ?? '').trim();
              if (!sn || !pt || !pi || !tag) return;
              const mappedType =
                pt === 'INPUT' ? 'input' :
                pt === 'OUTPUT' ? 'output' :
                pt === 'VARIABLE' ? 'variable' : null;
              if (!mappedType) return;
              const key = `${sn}:${mappedType}:${pi}`;
              if (!haystackByPointKey[key]) haystackByPointKey[key] = [];
              if (!haystackByPointKey[key].includes(tag)) haystackByPointKey[key].push(tag);
            });
          }
        } catch (error) {
          LogUtil.Warn('Failed to load backend Haystack tags; using derived tags only:', error);
        }

        // Load brick classes
        try {
          const bcResponse = await fetch(`${API_BASE_URL}/api/haystack/auto-tagging/brick-classes`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ serialNumbers: selectedDevices.map(d => d.serialNumber) }),
          });
          if (bcResponse.ok) {
            const bcPayload = await bcResponse.json();
            const entries: any[] = Array.isArray(bcPayload?.entries) ? bcPayload.entries : [];
            entries.forEach((entry: any) => {
              const sn = Number(entry?.serial_number ?? 0);
              const pt = String(entry?.point_type ?? '').trim().toUpperCase();
              const pi = String(entry?.point_index ?? '').trim();
              const bc = String(entry?.brick_class ?? '').trim();
              if (!sn || !pt || !pi || !bc) return;
              const mappedType = pt === 'INPUT' ? 'input' : pt === 'OUTPUT' ? 'output' : pt === 'VARIABLE' ? 'variable' : null;
              if (!mappedType) return;
              const key = `${sn}:${mappedType}:${pi}`;
              brickClassByPointKey[key] = bc;
            });
          }
        } catch (error) {
          LogUtil.Warn('Failed to load brick classes:', error);
        }

        if (!cancelled) {
          setAllPoints(merged);
          setSelectedPointKeys(new Set());
          setPointBrickClasses(brickClassByPointKey);
          setPointTags(() => {
            const next: Record<string, string[]> = {};
            // Track which point keys have an explicit DB entry (even if empty after a Clear All).
            // For those, the DB is the source of truth — do NOT re-derive.
            // Only derive tags for points that have never been written to the DB yet.
            const dbKeys = new Set(Object.keys(haystackByPointKey));

            merged.forEach((point) => {
              if (dbKeys.has(point.key)) {
                // DB entry exists → use it exactly (empty = user cleared, preserve that)
                next[point.key] = haystackByPointKey[point.key];
              } else {
                // No DB entry yet → derive initial tags so the point isn't blank on first view
                next[point.key] = deriveHaystackTagsForPoint(point);
              }
            });

            return next;
          });
        }
      } finally {
        if (!cancelled) setLoadingPoints(false);
      }
    };

    loadPoints();
    return () => {
      cancelled = true;
    };
  }, [selectedDevices, loadRevision]);

  const visiblePoints = useMemo(() => {
    let pts = activeTypeTab === 'all' ? allPoints : allPoints.filter(p => p.type === activeTypeTab);

    const q = pointSearch.trim().toLowerCase();
    if (q) {
      pts = pts.filter(p =>
        p.pointLabel.toLowerCase().includes(q) || p.fullLabel.toLowerCase().includes(q)
      );
    }

    if (tagStateFilter === 'tagged') {
      pts = pts.filter(p => (pointTags[p.key] ?? []).length > 0);
    } else if (tagStateFilter === 'untagged') {
      pts = pts.filter(p => (pointTags[p.key] ?? []).length === 0);
    }

    if (filterTags.length > 0) {
      pts = pts.filter(p => {
        const tags = pointTags[p.key] ?? [];
        return filterTags.every(tag => tags.includes(tag));
      });
    }

    return pts;
  }, [allPoints, activeTypeTab, pointSearch, filterTags, pointTags, tagStateFilter]);

  const countByType = useMemo(() => ({
    input: allPoints.filter(p => p.type === 'input').length,
    output: allPoints.filter(p => p.type === 'output').length,
    variable: allPoints.filter(p => p.type === 'variable').length,
  }), [allPoints]);

  const handleTogglePoint = (key: string, checked: boolean) => {
    setSelectedPointKeys(prev => {
      const next = new Set(prev);
      if (checked) next.add(key);
      else next.delete(key);
      return next;
    });
  };

  const handleTypeChipClick = (tab: TabType) => {
    setActiveTypeTab(tab);
  };

  const addTagFilter = () => {
    const tag = filterTagInput.trim().toLowerCase();
    if (!tag) return;
    setFilterTags(prev => (prev.includes(tag) ? prev : [...prev, tag]));
    setFilterTagInput('');
  };

  const applyTagToSelected = () => {
    const tag = applyTagInput.trim().toLowerCase();
    if (!tag) return;

    setPointTags(prev => {
      const next = { ...prev };
      selectedPointKeys.forEach(key => {
        const tags = next[key] ?? [];
        if (!tags.includes(tag)) next[key] = [...tags, tag];
      });
      return next;
    });
    setApplyTagInput('');
  };

  const applyQuickTag = (rawTag: string) => {
    const tag = rawTag.trim().toLowerCase();
    if (!tag || selectedPointKeys.size === 0) return;

    setPointTags(prev => {
      const next = { ...prev };
      selectedPointKeys.forEach(key => {
        const tags = next[key] ?? [];
        if (!tags.includes(tag)) next[key] = [...tags, tag];
      });
      return next;
    });
  };

  const resetSelectedPointsToHaystackDefaults = () => {
    if (selectedPointKeys.size === 0) return;

    setPointTags((prev) => {
      const next = { ...prev };
      selectedPointKeys.forEach((key) => {
        const point = allPoints.find((item) => item.key === key);
        if (!point) return;
        next[key] = deriveHaystackTagsForPoint(point);
      });
      return next;
    });
  };

  const showStatusBar = (type: 'info' | 'success' | 'error', message: string, autoHideMs = 4000) => {
    setStatusBar({ type, message });
    if (autoHideMs > 0) setTimeout(() => setStatusBar(null), autoHideMs);
  };

  const clearTagsOnSelected = async () => {
    if (selectedPointKeys.size === 0) return;
    const snapshot: Record<string, string[]> = {};
    selectedPointKeys.forEach(k => { snapshot[k] = []; });
    setPointTags((prev) => {
      const next = { ...prev };
      selectedPointKeys.forEach((key) => { next[key] = []; });
      return next;
    });
    showStatusBar('info', `Clearing tags on ${selectedPointKeys.size} point(s)…`, 0);
    try {
      await saveTagsToBackend(snapshot);
      showStatusBar('success', `Tags cleared on ${selectedPointKeys.size} point(s).`);
    } catch (e) {
      LogUtil.Warn('Failed to clear selected tags in backend:', e);
      showStatusBar('error', 'Failed to clear tags — check the console for details.');
    }
  };

  const clearAllTags = async () => {
    const snapshot: Record<string, string[]> = {};
    allPoints.forEach(p => { snapshot[p.key] = []; });
    setPointTags((prev) => {
      const next = { ...prev };
      Object.keys(next).forEach((key) => { next[key] = []; });
      return next;
    });
    showStatusBar('info', 'Clearing all tags…', 0);
    try {
      await saveTagsToBackend(snapshot);
      showStatusBar('success', `All tags cleared (${allPoints.length} point(s)).`);
    } catch (e) {
      LogUtil.Warn('Failed to clear all tags in backend:', e);
      showStatusBar('error', 'Failed to clear all tags — check the console for details.');
    }
  };

  const handleConfirmClearAll = () => setConfirmDialog('clearAll');
  const handleConfirmClearSel = () => setConfirmDialog('clearSel');

  const executeConfirmedAction = () => {
    if (confirmDialog === 'clearAll') clearAllTags();
    if (confirmDialog === 'clearSel') clearTagsOnSelected();
    setConfirmDialog(null);
  };

  const rebuildHaystackFromBackend = async () => {
    if (selectedDeviceSerials.size === 0 || rebuildInProgress) {
      return;
    }

    setRebuildInProgress(true);
    showStatusBar('info', 'Auto-Tag running — re-deriving tags from device metadata…', 0);

    try {
      const serialNumbers = Array.from(selectedDeviceSerials);
      const response = await fetch(`${API_BASE_URL}/api/haystack/rebuild`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ serialNumbers }),
      });

      if (!response.ok) {
        throw new Error(`Failed with status ${response.status}`);
      }

      const payload = await response.json();
      const updated = Number(payload?.updated ?? serialNumbers.length);
      showStatusBar('success', `Auto-Tag complete — rebuilt tags for ${updated} device(s).`);
      setLoadRevision((prev) => prev + 1);
    } catch (error) {
      LogUtil.Warn('Failed to rebuild Haystack tags from backend:', error);
      showStatusBar('error', 'Auto-Tag failed — could not reach the backend. Check that the server is running.');
    } finally {
      setRebuildInProgress(false);
    }
  };

  const removeFilterTag = (tag: string) => {
    setFilterTags(prev => prev.filter(t => t !== tag));
  };

  const removePointTag = (key: string, tag: string) => {
    setPointTags(prev => ({ ...prev, [key]: (prev[key] ?? []).filter(t => t !== tag) }));
  };

  const saveTagsToBackend = async (tagsSnapshot: Record<string, string[]>) => {
    const updates = allPoints
      .filter(p => p.key in tagsSnapshot)
      .map(p => ({
        serial_number: p.serial,
        point_type: p.type === 'input' ? 'INPUT' : p.type === 'output' ? 'OUTPUT' : 'VARIABLE',
        point_index: p.index,
        point_id: `dev${p.serial}.${p.type === 'input' ? 'in' : p.type === 'output' ? 'out' : 'var'}${p.index}`,
        set_tags: tagsSnapshot[p.key] ?? [],
        brick_class: pointBrickClasses[p.key] ?? undefined,
      }));
    if (updates.length === 0) return;
    const response = await fetch(`${API_BASE_URL}/api/haystack/point-tags/write`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(updates),
    });
    if (!response.ok) throw new Error(`Save tags failed: ${response.status}`);
  };

  const handleSaveTags = async () => {
    showStatusBar('info', 'Saving tags to database…', 0);
    try {
      await saveTagsToBackend(pointTags);
      showStatusBar('success', `Tags saved — ${allPoints.length} point(s) updated.`);
    } catch (e) {
      LogUtil.Warn('Failed to save tags to backend:', e);
      showStatusBar('error', 'Save failed — could not reach the backend. Check that the server is running.');
    }
  };

  const handleApplyTagKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      applyTagToSelected();
    }
  };

  const handleFilterTagKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      addTagFilter();
    }
  };

  const allKnownTags = useMemo(() => {
    const tags = new Set<string>();
    Object.values(pointTags).forEach(list => list.forEach(tag => tags.add(tag)));
    return Array.from(tags)
      .filter(t => !t.startsWith('curVal:'))
      .sort((a, b) => a.localeCompare(b));
  }, [pointTags]);

  const taggedPointsCount = useMemo(
    () => allPoints.filter(p => (pointTags[p.key] ?? []).length > 0).length,
    [allPoints, pointTags]
  );

  const validationSummary = useMemo(() => {
    let selectedWithoutTags = 0;
    let selectedSemanticConflicts = 0;

    selectedPointKeys.forEach((key) => {
      const tags = pointTags[key] ?? [];
      if (tags.length === 0) selectedWithoutTags += 1;
      const semanticCount = tags.filter(tag => SEMANTIC_TAGS.has(tag)).length;
      if (semanticCount > 1) selectedSemanticConflicts += 1;
    });

    return {
      selectedWithoutTags,
      selectedSemanticConflicts,
    };
  }, [pointTags, selectedPointKeys]);

  return (
    <div className={styles.page}>
      {/* ── Top status / info bar ── */}
      {statusBar && (
        <div className={`${styles.statusBar} ${styles[`statusBar_${statusBar.type}`]}`}>
          <span className={styles.statusBarIcon}>
            {statusBar.type === 'success' ? '✓' : statusBar.type === 'error' ? '⚠' : 'ℹ'}
          </span>
          <span className={styles.statusBarMessage}>{statusBar.message}</span>
          <button className={styles.statusBarDismiss} onClick={() => setStatusBar(null)}>×</button>
        </div>
      )}
      {(validationSummary.selectedWithoutTags > 0 || validationSummary.selectedSemanticConflicts > 0) && (
        <div className={styles.validationBanner}>
          <strong>Tag Validation:</strong>
          {validationSummary.selectedWithoutTags > 0 && (
            <span>{validationSummary.selectedWithoutTags} selected point(s) have no tags.</span>
          )}
          {validationSummary.selectedSemanticConflicts > 0 && (
            <span>{validationSummary.selectedSemanticConflicts} selected point(s) have conflicting semantic tags.</span>
          )}
        </div>
      )}

      {/* ── Two-panel Haystack workspace ── */}
      <div className={styles.main}>
        <aside className={styles.leftPanel}>
          {/* ── Panel header with action buttons ── */}
          <div className={styles.panelHeader}>
            <span className={styles.panelTitle}>Tag Workspace</span>
            <div className={styles.panelHeaderActions}>
              <button
                className={styles.headerActionBtn}
                onClick={rebuildHaystackFromBackend}
                disabled={selectedDevices.length === 0 || rebuildInProgress}
                title="Auto-Tag: re-derive static tags (unit, kind, equipRef) from device metadata for all points. Safe to run anytime — does not overwrite tags you added manually."
              >
                {rebuildInProgress ? '⟳…' : 'Auto-Tag'}
              </button>
              <button
                className={styles.headerActionBtnPrimary}
                onClick={handleSaveTags}
                disabled={allPoints.length === 0 || rebuildInProgress}
                title="Save Tags: push all current tag edits to the database"
              >
                Save Tags
              </button>
              <button
                className={styles.headerActionBtnDanger}
                onClick={handleConfirmClearAll}
                disabled={allPoints.length === 0}
                title="Clear All Tags: remove all tags from every point on this device"
              >
                Clear All
              </button>
              <button
                className={styles.headerActionBtnDanger}
                onClick={handleConfirmClearSel}
                disabled={selectedPointKeys.size === 0}
                title="Clear Selected: remove all tags from the currently checked rows only"
              >
                Clear Sel.
              </button>
            </div>
          </div>

          <div className={styles.panelBody}>
            {/* Workflow hint */}
            <div className={styles.workflowHint}>
              <span className={styles.workflowStep}>1</span>
              <span>Filter &amp; select rows on the right</span>
              <span className={styles.hintArrow}>→</span>
              <span className={styles.workflowStep}>2</span>
              <span>Apply tags here</span>
            </div>

            {/* ─── APPLY TAGS (always visible) ─── */}
            <div className={styles.flatSection}>
              <div className={styles.flatSectionLabel}>Apply Tags</div>
              <div className={styles.sectionRow}>
                <input
                  className={styles.tagInput}
                  value={applyTagInput}
                  onChange={e => setApplyTagInput(e.target.value)}
                  onKeyDown={handleApplyTagKeyDown}
                  placeholder="Custom tag (e.g. critical)"
                />
                <button
                  className={styles.tagActionBtn}
                  onClick={applyTagToSelected}
                  disabled={selectedPointKeys.size === 0 || !applyTagInput.trim()}
                >
                  + Add to {selectedPointKeys.size}
                </button>
              </div>

              <div className={styles.quickTagRow}>
                {QUICK_TAGS.map((tag) => (
                  <button
                    key={tag}
                    className={styles.knownTagBtn}
                    onClick={() => applyQuickTag(tag)}
                    disabled={selectedPointKeys.size === 0}
                    title={`Apply "${tag}" to ${selectedPointKeys.size} selected point(s)`}
                  >
                    {tag}
                  </button>
                ))}
              </div>

              <button
                className={styles.tagActionBtn}
                onClick={resetSelectedPointsToHaystackDefaults}
                disabled={selectedPointKeys.size === 0}
              >
                ↺ Reset selected to defaults
              </button>
            </div>

            {/* ─── FILTER POINTS ─── */}
            <div className={styles.flatSection}>
              <div className={styles.flatSectionLabel}>Filter Points</div>
              <div className={styles.sectionRow}>
                <input
                  className={styles.tagInput}
                  value={filterTagInput}
                  onChange={e => setFilterTagInput(e.target.value)}
                  onKeyDown={handleFilterTagKeyDown}
                  placeholder="Filter by tag"
                />
                <button className={styles.tagActionBtn} onClick={addTagFilter} disabled={!filterTagInput.trim()}>
                  <FilterRegular style={{ fontSize: '11px' }} /> Add
                </button>
              </div>

              <div className={styles.tagStateTabs}>
                {(['all', 'tagged', 'untagged'] as TagStateFilter[]).map(state => (
                  <button
                    key={state}
                    className={`${styles.tagStateTab} ${tagStateFilter === state ? styles.tagStateTabActive : ''}`}
                    onClick={() => setTagStateFilter(state)}
                  >
                    {state === 'all' ? 'All' : state === 'tagged' ? 'Tagged' : 'Untagged'}
                  </button>
                ))}
              </div>

              {filterTags.length > 0 ? (
                <div className={styles.filterChips}>
                  <span className={styles.filterChipsLabel}>Active:</span>
                  {filterTags.map(tag => (
                    <span key={tag} className={styles.filterChip}>
                      {tag}
                      <button
                        className={styles.chipRemove}
                        aria-label={`Remove filter ${tag}`}
                        onClick={() => removeFilterTag(tag)}
                      >×</button>
                    </span>
                  ))}
                  <button className={styles.clearFilters} onClick={() => setFilterTags([])}>Clear all</button>
                </div>
              ) : (
                <span className={styles.helperText}>No active tag filters</span>
              )}

              <div className={styles.knownTags}>
                <span className={styles.filterChipsLabel}>Known:</span>
                {allKnownTags.length > 0 ? allKnownTags.map(tag => (
                  <button
                    key={tag}
                    className={styles.knownTagBtn}
                    onClick={() => setFilterTags(prev => (prev.includes(tag) ? prev : [...prev, tag]))}
                  >
                    {tag}
                  </button>
                )) : <span className={styles.helperText}>No tags yet</span>}
              </div>
            </div>

          </div>
        </aside>

        <section className={styles.rightPanel}>
          <div className={styles.secondaryBar}>
            {selectedDevice && (
              <div className={styles.deviceContextRow}>
                <span className={styles.deviceContextLabel}>Device</span>
                <span className={styles.deviceContextValue}>
                  {selectedDevice.nameShowOnTree || selectedDevice.productName || `SN-${selectedDevice.serialNumber}`}
                </span>
                <span className={styles.deviceContextMeta}>SN {selectedDevice.serialNumber}</span>
              </div>
            )}
            <div className={styles.typeFilterBar}>
              <div className={styles.typeTabs}>
                {([
                  { key: 'all', label: 'All points', count: allPoints.length },
                  { key: 'input', label: 'Inputs', count: countByType.input },
                  { key: 'output', label: 'Outputs', count: countByType.output },
                  { key: 'variable', label: 'Variables', count: countByType.variable },
                ] as Array<{ key: TabType; label: string; count: number }>).map(item => {
                  const active = activeTypeTab === item.key;
                  return (
                    <button
                      key={item.key}
                      className={`${styles.typeTab} ${active ? styles.typeTabActive : ''}`}
                      onClick={() => handleTypeChipClick(item.key)}
                    >
                      {item.label}
                      {item.count > 0 && <span className={styles.tabCount}>{item.count}</span>}
                    </button>
                  );
                })}
              </div>
              <button
                type="button"
                className={styles.clearSelectionBtn}
                onClick={() => setSelectedPointKeys(prev => {
                  const next = new Set(prev);
                  visiblePoints.forEach(p => next.add(p.key));
                  return next;
                })}
                disabled={visiblePoints.length === 0}
              >
                Select all visible
              </button>
              <button
                type="button"
                className={styles.clearSelectionBtn}
                onClick={() => setSelectedPointKeys(new Set())}
                disabled={selectedPointKeys.size === 0}
              >
                Clear selection
              </button>
              <div className={styles.statsRow}>
                <span className={styles.statsChip}>Visible {visiblePoints.length}</span>
                <span className={styles.statsChip}>Selected {selectedPointKeys.size}</span>
                <span className={styles.statsChip}>Tagged {taggedPointsCount}</span>
              </div>
              <div className={styles.typeSearchWrap}>
                <input
                  className={styles.typeSearchInput}
                  value={pointSearch}
                  onChange={e => setPointSearch(e.target.value)}
                  placeholder="Search label / full label"
                  aria-label="Search by label or full label"
                />
                {pointSearch.length > 0 && (
                  <button
                    type="button"
                    className={styles.typeSearchClear}
                    onClick={() => setPointSearch('')}
                    aria-label="Clear search"
                  >
                    ×
                  </button>
                )}
              </div>
            </div>
          </div>

          {/* Points list */}
          <div className={styles.pointsWrap}>
            {loadingPoints ? (
              <div className={styles.empty}>Loading points…</div>
            ) : selectedDevices.length === 0 ? (
              <div className={styles.empty}>No devices available.</div>
            ) : visiblePoints.length === 0 ? (
              <div className={styles.empty}>No points match the current filters.</div>
            ) : (
              <table className={styles.pointTable}>
                <colgroup>
                  <col className={styles.colCheck} />
                  <col className={styles.colType} />
                  <col className={styles.colPoint} />
                  <col className={styles.colLabel} />
                  <col className={styles.colFullLabel} />
                  <col className={styles.colTags} />
                  <col className={styles.colBrick} />
                </colgroup>
                <thead>
                  <tr>
                    <th className={styles.checkCol}>
                      <input
                        type="checkbox"
                        className={styles.nativeCheck}
                        ref={el => {
                          if (el) el.indeterminate =
                            visiblePoints.some(p => selectedPointKeys.has(p.key)) &&
                            !visiblePoints.every(p => selectedPointKeys.has(p.key));
                        }}
                        checked={visiblePoints.length > 0 && visiblePoints.every(p => selectedPointKeys.has(p.key))}
                        onChange={e => {
                          if (e.target.checked) {
                            setSelectedPointKeys(prev => {
                              const next = new Set(prev);
                              visiblePoints.forEach(p => next.add(p.key));
                              return next;
                            });
                          } else {
                            setSelectedPointKeys(prev => {
                              const next = new Set(prev);
                              visiblePoints.forEach(p => next.delete(p.key));
                              return next;
                            });
                          }
                        }}
                        aria-label="Select / deselect all visible points"
                      />
                    </th>
                    <th>Type</th>
                    <th>Point</th>
                    <th>Label</th>
                    <th>Full Label</th>
                    <th>Tags</th>
                    <th>Brick Class</th>
                  </tr>
                </thead>
                <tbody>
                  {visiblePoints.map(p => {
                    const tags = pointTags[p.key] ?? [];
                    return (
                      <tr key={p.key} className={selectedPointKeys.has(p.key) ? styles.rowSelected : ''}>
                        <td>
                          <input
                            type="checkbox"
                            className={styles.nativeCheck}
                            aria-label={`Select point ${p.type.toUpperCase()} ${p.index} on SN-${p.serial}`}
                            checked={selectedPointKeys.has(p.key)}
                            onChange={e => handleTogglePoint(p.key, e.target.checked)}
                          />
                        </td>
                        <td>
                          <span className={`${styles.typeTag} ${styles[`typeTag_${p.type}`]}`}>
                            {labelizeType(p.type)}
                          </span>
                        </td>
                        <td className={styles.monoCell}>{p.type.charAt(0).toUpperCase()}{p.index}</td>
                        <td className={styles.truncateText} title={p.pointLabel}>{p.pointLabel}</td>
                        <td className={styles.truncateText} title={p.fullLabel}>{p.fullLabel}</td>
                        <td>
                          <div className={styles.pointTagsCell}>
                            {(() => {
                              const visibleTags = tags.filter(t => !t.startsWith('curVal:'));
                              return visibleTags.length === 0 ? (
                                <span className={styles.noTags}>No tags</span>
                              ) : (
                                visibleTags.map(tag => (
                                  <span key={tag} className={styles.pointTagChip}>
                                    {tag}
                                    <button
                                      className={styles.chipRemove}
                                      aria-label={`Remove tag ${tag}`}
                                      onClick={() => removePointTag(p.key, tag)}
                                    >×</button>
                                  </span>
                                ))
                              );
                            })()}
                          </div>
                        </td>
                        <td>
                          <input
                            className={styles.brickClassInput}
                            value={pointBrickClasses[p.key] || ''}
                            onChange={e => setPointBrickClasses(prev => ({ ...prev, [p.key]: e.target.value }))}
                            placeholder="—"
                            title="Brick class (e.g. Supply_Air_Temperature_Sensor). Clear to remove."
                          />
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            )}
          </div>
        </section>
      </div>

      {/* Confirmation Dialog for Clear operations */}
      <Dialog open={confirmDialog !== null} onOpenChange={() => setConfirmDialog(null)}>
        <DialogSurface>
          <DialogBody>
            <DialogTitle>
              <Text size={300} weight="semibold">
                {confirmDialog === 'clearAll' ? 'Clear All Tags' : 'Clear Selected Tags'}
              </Text>
            </DialogTitle>
            <DialogContent>
              <Text size={200}>
                {confirmDialog === 'clearAll'
                  ? `Are you sure you want to remove all tags from every point on this device (${allPoints.length} point(s))? This action cannot be undone.`
                  : `Are you sure you want to remove all tags from the ${selectedPointKeys.size} selected point(s)? This action cannot be undone.`
                }
              </Text>
            </DialogContent>
            <DialogActions>
              <Button size="small" appearance="secondary" onClick={() => setConfirmDialog(null)}>Cancel</Button>
              <Button
                size="small"
                style={{ backgroundColor: '#b91c1c', color: '#fff', border: '1px solid #b91c1c' }}
                onClick={executeConfirmedAction}
              >
                Clear
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </div>
  );
};

export default TrendPolicyPage;