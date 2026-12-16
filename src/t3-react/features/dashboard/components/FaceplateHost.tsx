/**
 * FaceplateHost — draws the faceplate for the resolved model.
 *
 * One default layout is used for every device: the T3-BB faceplate drawing.
 * The model's channel counts decide how many UI / DO / AO rows and tag cells are
 * drawn (a TSTAT11 draws 10 UI + 5 DO + 2 AO; a T3-BB draws 32 + 12 + 12), so
 * every device is drawn as its hardware panel.
 */
import React from 'react';
import type { DeviceInfo } from '../../../shared/types/device';
import type { DeviceModel } from '../../../shared/services/deviceModel';
import type { ChannelState } from '../../../shared/services/faceplateBinding';
import type { PortActivityState } from '../../../shared/hooks/useDevicePortActivity';
import { DeviceFaceplate } from './DeviceFaceplate';

export interface FaceplateHostProps {
  device: DeviceInfo | null;
  online: boolean;
  model: DeviceModel | null;
  states: Record<string, ChannelState>;
  height?: number;
  writingChannel?: string | null;
  portActivity?: PortActivityState | null;
  onToggleChannel?: (channelId: string) => void;
  selectedChannel?: string | null;
  onSelectChannel?: (channelId: string) => void;
  noticeReason?: string | null;
  noticeDetail?: string | null;
}

export const FaceplateHost: React.FC<FaceplateHostProps> = ({
  device,
  online,
  model,
  states,
  height,
  writingChannel,
  portActivity,
  onToggleChannel,
  selectedChannel,
  onSelectChannel,
  noticeReason,
  noticeDetail,
}) => (
  <DeviceFaceplate
    device={device}
    online={online}
    model={model}
    states={states}
    height={height}
    writingChannel={writingChannel}
    portActivity={portActivity}
    onToggleChannel={onToggleChannel}
    selectedChannel={selectedChannel}
    onSelectChannel={onSelectChannel}
    noticeReason={noticeReason}
    noticeDetail={noticeDetail}
  />
);
