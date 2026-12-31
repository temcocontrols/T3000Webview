/**
 * PointRow - one point in a list: a small id pill in front of the title, the
 * subtitle under it, the reading with its unit on the right and the manual
 * switch. No chevron.
 */

import React from 'react';

export interface PointRowProps {
  pointId: string;
  title: string;
  subtitle: string;
  value: string;
  unit?: string;
  manual: boolean;
  alarm?: boolean;
  busy?: boolean;
  onOpen: () => void;
  onToggleMode: () => void;
}

export const PointRow: React.FC<PointRowProps> = ({
  pointId,
  title,
  subtitle,
  value,
  unit,
  manual,
  alarm,
  busy,
  onOpen,
  onToggleMode,
}) => (
  <div
    className="row"
    role="button"
    tabIndex={0}
    onClick={onOpen}
    onKeyDown={(event) => {
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        onOpen();
      }
    }}
    aria-label={`${pointId} ${title}. Open point`}
  >
    <span className="text">
      <b>
        <span className={alarm ? 'lead id bad' : manual ? 'lead id warn' : 'lead id'}>{pointId}</span>
        {title}
      </b>
      <span>{subtitle}</span>
    </span>

    <span className="reading" style={alarm ? { color: 'var(--danger)' } : undefined}>
      <b>{busy ? '...' : value}</b>
      <span>{unit || '\u00A0'}</span>
    </span>

    <button
      type="button"
      className="switch"
      role="switch"
      aria-checked={manual}
      aria-label={`${pointId} manual mode`}
      onClick={(event) => {
        event.stopPropagation();
        onToggleMode();
      }}
    />
  </div>
);
