/**
 * PidLoopRow - one loop in the list, built like the point row: the slot pill
 * (PID 1) in front of the input point's name, the setpoint under it, the output
 * percentage as the reading and the Auto/Manual switch.
 */

import React from 'react';

export interface PidLoopRowProps {
  slot: string;
  title: string;
  subtitle: string;
  /** Output percentage, already formatted ("42.5%"). */
  output: string;
  /** Auto/Manual switch: on = manual (1), grey = auto (0). */
  manual: boolean;
  busy?: boolean;
  onOpen: () => void;
  onToggleMode: () => void;
}

export const PidLoopRow: React.FC<PidLoopRowProps> = ({
  slot,
  title,
  subtitle,
  output,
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
    aria-label={`${slot} ${title}. Open PID loop`}
  >
    <span className="text">
      <b>
        <span className={manual ? 'lead id warn' : 'lead id'}>{slot}</span>
        {title}
      </b>
      <span>{subtitle}</span>
    </span>

    <span className="reading">
      <b>{busy ? '...' : output}</b>
      <span>{manual ? 'manual' : 'auto'}</span>
    </span>

    <button
      type="button"
      className="switch"
      role="switch"
      aria-checked={manual}
      aria-label={`${slot} manual mode`}
      onClick={(event) => {
        event.stopPropagation();
        onToggleMode();
      }}
    />
  </div>
);
