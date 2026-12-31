/**
 * ProgramList - the list body of the phone Programs page, built like the Inputs
 * list: search pill, filter chips, row list, one muted note.
 */

import React, { useMemo, useState } from 'react';
import { MobileIcon } from '../../../components/MobileIcon/MobileIcon';
import { ProgramRow } from './ProgramRow';

export interface ProgramListItem {
  index: string;
  programId: string;
  title: string;
  subtitle: string;
  on: boolean;
  manual: boolean;
}

type ProgramFilter = 'all' | 'on' | 'off' | 'manual';

const CHIPS: Array<{ id: ProgramFilter; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'on', label: 'ON' },
  { id: 'off', label: 'OFF' },
  { id: 'manual', label: 'Manual' },
];

const matches = (item: ProgramListItem, search: string, filter: ProgramFilter): boolean => {
  if (filter === 'on' && !item.on) return false;
  if (filter === 'off' && item.on) return false;
  if (filter === 'manual' && !item.manual) return false;
  const needle = search.trim().toLowerCase();
  if (!needle) return true;
  return `${item.programId} ${item.title} ${item.subtitle}`.toLowerCase().includes(needle);
};

export interface ProgramListProps {
  items: ProgramListItem[];
  loading: boolean;
  error?: string | null;
  refreshing?: boolean;
  hasDevice: boolean;
  onReadDevice: () => void;
  onToggleMode: (index: string) => void;
  onOpen: (index: string) => void;
}

export const ProgramList: React.FC<ProgramListProps> = ({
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
  const [filter, setFilter] = useState<ProgramFilter>('all');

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
        <div className="muted">Pick a device to see its programs.</div>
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
          placeholder="Search programs"
          aria-label="Search programs"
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
          <div className="muted">Loading programs...</div>
        </div>
      ) : error && items.length === 0 ? (
        <div className="empty">
          <div>
            <b>Could not load programs</b>
          </div>
          <div className="muted">{error}</div>
          <button type="button" className="btn primary" onClick={onReadDevice} disabled={refreshing}>
            {refreshing ? 'Reading...' : 'Try again'}
          </button>
        </div>
      ) : items.length === 0 ? (
        <div className="empty">
          <div>
            <b>No programs loaded</b>
          </div>
          <div className="muted">Read them from the panel to see the program list.</div>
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
            <ProgramRow
              key={item.index}
              programId={item.programId}
              title={item.title}
              subtitle={item.subtitle}
              on={item.on}
              manual={item.manual}
              onOpen={() => onOpen(item.index)}
              onToggleMode={() => onToggleMode(item.index)}
            />
          ))}
        </div>
      )}

      <div className="muted">
        Switch: <b>on = manual (1)</b>, grey = auto (0). Tap a row for the program page — the code
        itself is edited in T3000 on a PC.
      </div>
    </>
  );
};
