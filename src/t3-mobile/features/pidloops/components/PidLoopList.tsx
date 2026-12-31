/**
 * PidLoopList - the list body of the phone PID Loops page, built like the Inputs
 * list: search pill, filter chips, row list, one muted note.
 */

import React, { useMemo, useState } from 'react';
import { MobileIcon } from '../../../components/MobileIcon/MobileIcon';
import { PidLoopRow } from './PidLoopRow';

export interface PidLoopListItem {
  index: string;
  slot: string;
  title: string;
  subtitle: string;
  output: string;
  manual: boolean;
}

type LoopFilter = 'all' | 'auto' | 'manual';

const CHIPS: Array<{ id: LoopFilter; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'auto', label: 'Auto' },
  { id: 'manual', label: 'Manual' },
];

const matches = (item: PidLoopListItem, search: string, filter: LoopFilter): boolean => {
  if (filter === 'auto' && item.manual) return false;
  if (filter === 'manual' && !item.manual) return false;
  const needle = search.trim().toLowerCase();
  if (!needle) return true;
  return `${item.slot} ${item.title} ${item.subtitle}`.toLowerCase().includes(needle);
};

export interface PidLoopListProps {
  items: PidLoopListItem[];
  loading: boolean;
  error?: string | null;
  refreshing?: boolean;
  hasDevice: boolean;
  onReadDevice: () => void;
  onToggleMode: (index: string) => void;
  onOpen: (index: string) => void;
}

export const PidLoopList: React.FC<PidLoopListProps> = ({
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
  const [filter, setFilter] = useState<LoopFilter>('all');

  const visible = useMemo(
    () => items.filter((item) => matches(item, search, filter)),
    [items, search, filter]
  );

  if (!hasDevice) {
    return (
      <div className="empty">
        <div>
          <b>No device selected</b>
        </div>
        <div className="muted">Pick a device to see its PID loops.</div>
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
          placeholder="Search loops"
          aria-label="Search PID loops"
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
          <div className="muted">Loading PID loops...</div>
        </div>
      ) : error && items.length === 0 ? (
        <div className="empty">
          <div>
            <b>Could not load the PID loops</b>
          </div>
          <div className="muted">{error}</div>
          <button type="button" className="btn primary" onClick={onReadDevice} disabled={refreshing}>
            {refreshing ? 'Reading...' : 'Try again'}
          </button>
        </div>
      ) : (
        <div className="list">
          {visible.map((item) => (
            <PidLoopRow
              key={item.index}
              slot={item.slot}
              title={item.title}
              subtitle={item.subtitle}
              output={item.output}
              manual={item.manual}
              onOpen={() => onOpen(item.index)}
              onToggleMode={() => onToggleMode(item.index)}
            />
          ))}
        </div>
      )}

      {items.length > 0 && visible.length === 0 ? (
        <div className="empty">
          <div className="muted">Nothing matches this filter.</div>
        </div>
      ) : null}

      <div className="muted">
        Switch: <b>on = manual (1)</b>, grey = auto (0). Tap a loop for its page — gains, output and
        the input / setpoint live there.
      </div>
    </>
  );
};
