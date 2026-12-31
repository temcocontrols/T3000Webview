/**
 * ScheduleRow - one schedule in the list, built like the point row: the id pill
 * (SCH1) in front of the title, the subtitle under it, the ON/OFF reading on the
 * right and the manual switch.
 */

import React from 'react';

export interface ScheduleRowProps {
  scheduleId: string;
  title: string;
  subtitle: string;
  on: boolean;
  /** Auto/Manual switch: on = manual (1), grey = auto (0). */
  manual: boolean;
  busy?: boolean;
  onOpen: () => void;
  onToggleMode: () => void;
}

export const ScheduleRow: React.FC<ScheduleRowProps> = ({
  scheduleId,
  title,
  subtitle,
  on,
  manual,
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
    aria-label={`${scheduleId} ${title}. Open schedule`}
  >
    <span className="text">
      <b>
        <span className={manual ? 'lead id warn' : 'lead id'}>{scheduleId}</span>
        {title}
      </b>
      <span>{subtitle}</span>
    </span>

    <span className="reading" style={on ? { color: 'var(--success)' } : undefined}>
      <b>{busy ? '...' : on ? 'ON' : 'OFF'}</b>
      <span>{on ? 'output' : '\u00A0'}</span>
    </span>

    <button
      type="button"
      className="switch"
      role="switch"
      aria-checked={manual}
      aria-label={`${scheduleId} manual mode`}
      onClick={(event) => {
        event.stopPropagation();
        onToggleMode();
      }}
    />
  </div>
);
