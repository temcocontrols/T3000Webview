/**
 * ProgramRow - one program in the list, built like the point row: the id pill
 * (PRG1) in front of the title, the run time under it, the ON/OFF status as the
 * reading and the manual switch.
 */

import React from 'react';

export interface ProgramRowProps {
  programId: string;
  title: string;
  subtitle: string;
  /** Status: ON = the program is running. */
  on: boolean;
  /** Auto/Manual switch: on = manual (1), grey = auto (0). */
  manual: boolean;
  busy?: boolean;
  onOpen: () => void;
  onToggleMode: () => void;
}

export const ProgramRow: React.FC<ProgramRowProps> = ({
  programId,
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
    aria-label={`${programId} ${title}. Open program`}
  >
    <span className="text">
      <b>
        <span className={manual ? 'lead id warn' : 'lead id'}>{programId}</span>
        {title}
      </b>
      <span>{subtitle}</span>
    </span>

    <span className="reading" style={on ? { color: 'var(--success)' } : undefined}>
      <b>{busy ? '...' : on ? 'ON' : 'OFF'}</b>
      <span>{on ? 'running' : '\u00A0'}</span>
    </span>

    <button
      type="button"
      className="switch"
      role="switch"
      aria-checked={manual}
      aria-label={`${programId} manual mode`}
      onClick={(event) => {
        event.stopPropagation();
        onToggleMode();
      }}
    />
  </div>
);
