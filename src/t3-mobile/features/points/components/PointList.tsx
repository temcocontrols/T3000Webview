/**
 * PointList - the list body shared by Inputs, Outputs and Variables,
 * built the way the mock builds inputs.html: search pill, filter chips,
 * the row list, and one muted note under it. No action bar.
 */

import React, { useMemo, useState } from 'react';
import { MobileIcon } from '../../../components/MobileIcon/MobileIcon';
import { PointRow } from './PointRow';
import { filterPoints, type PointFilter } from '../filterPoints';

export interface PointListItem {
  index: string;
  pointId: string;
  title: string;
  subtitle: string;
  value: string;
  unit?: string;
  manual: boolean;
  analog: boolean;
  alarm?: boolean;
  busy?: boolean;
}

export interface PointListProps {
  items: PointListItem[];
  loading: boolean;
  error?: string;
  refreshing?: boolean;
  hasDevice: boolean;
  onReadDevice: () => void;
  onToggleMode: (index: string) => void;
  onOpen: (index: string) => void;
}

const CHIPS: Array<{ id: PointFilter; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'analog', label: 'Analog' },
  { id: 'digital', label: 'Digital' },
  { id: 'manual', label: 'Manual' },
];

export const PointList: React.FC<PointListProps> = ({
  items,
  loading,
  error,
  refreshing,
  hasDevice,
  onReadDevice,
  onToggleMode,
  onOpen,
}) => {
  const [search, setSearch] = useState('');
  const [filter, setFilter] = useState<PointFilter>('all');

  const visible = useMemo(() => filterPoints(items, search, filter), [items, search, filter]);

  if (!hasDevice) {
    return (
      <div className="empty">
        <div>
          <b>No device selected</b>
        </div>
        <div className="muted">Pick a device to see its points.</div>
      </div>
    );
  }

  return (
    <>
      <label className="search">
        <MobileIcon name="search" size={16} />
        <input
          type="search"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder="Search points"
          aria-label="Search points"
        />
      </label>

      <div className="chips">
        {CHIPS.map((chip) => (
          <button
            key={chip.id}
            type="button"
            className="chip"
            aria-pressed={filter === chip.id}
            onClick={() => setFilter(chip.id)}
          >
            {chip.label}
          </button>
        ))}
      </div>

      {loading && items.length === 0 ? (
        <div className="empty">
          <div className="muted">Loading points...</div>
        </div>
      ) : error && items.length === 0 ? (
        <div className="empty">
          <div>
            <b>Could not load points</b>
          </div>
          <div className="muted">{error}</div>
          <button type="button" className="btn primary" onClick={onReadDevice}>
            Try again
          </button>
        </div>
      ) : items.length === 0 ? (
        <div className="empty">
          <div>
            <b>No points loaded</b>
          </div>
          <div className="muted">Read them from the panel to see values.</div>
          <button type="button" className="btn primary" onClick={onReadDevice} disabled={refreshing}>
            {refreshing ? 'Reading...' : 'Read from device'}
          </button>
        </div>
      ) : visible.length === 0 ? (
        <div className="empty">
          <div className="muted">Nothing matches this filter.</div>
        </div>
      ) : (
        <div className="list">
          {visible.map((item) => (
            <PointRow
              key={item.index}
              pointId={item.pointId}
              title={item.title}
              subtitle={item.subtitle}
              value={item.value}
              unit={item.unit}
              manual={item.manual}
              alarm={item.alarm}
              busy={item.busy}
              onOpen={() => onOpen(item.index)}
              onToggleMode={() => onToggleMode(item.index)}
            />
          ))}
        </div>
      )}

      <div className="muted">
        Switch: <b>on = manual (1)</b>, grey = auto (0). Tap a row for the point page - range and units live
        there.
      </div>
    </>
  );
};
