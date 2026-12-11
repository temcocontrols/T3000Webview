/**
 * MobileDeviceChip — the selected device, always one tap from any page.
 */

import React from 'react';
import { MobileIcon } from '../components/MobileIcon/MobileIcon';

export interface MobileDeviceChipProps {
  name: string;
  meta: string;
  online: boolean;
  onOpen: () => void;
  /** Inside the unified home bar the chip opens downwards instead of sideways. */
  flat?: boolean;
}

export const MobileDeviceChip: React.FC<MobileDeviceChipProps> = ({ name, meta, online, onOpen, flat }) => (
  <button type="button" className="device-chip" onClick={onOpen} aria-label={`Selected device ${name}. Change device`}>
    <span className={online ? 'dot' : 'dot off'} />
    <span className="names">
      <b>{name}</b>
      <span>{meta}</span>
    </span>
    <MobileIcon name={flat ? 'down' : 'chevron'} size={14} />
  </button>
);
