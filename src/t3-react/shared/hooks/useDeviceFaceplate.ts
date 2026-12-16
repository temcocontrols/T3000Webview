/**
 * useDeviceFaceplate — the single state machine behind the Home faceplate.
 *
 *   device (from the tree / hero selector)
 *     → useDeviceModel   : mini_type → model (counts + layout)
 *     → buildChannelMap  : UI1..UIn / DO1..DOn / AO1..AOn → point rows
 *     → useDevicePoints  : database rows + live Action 17 read + poll
 *     → toChannelStates  : per-channel lamp / rocker / tag state
 *     → toggleOutput     : rocker click → same write path as the Outputs page
 *
 * See Documentation/faceplate/04-binding-design.md.
 */

import { useCallback, useMemo, useState } from 'react';
import type { DeviceInfo } from '../types/device';
import {
  buildChannelMap,
  describeChannelMap,
  getMiniTypeDisplayName,
  getProductClassInfo,
  MAX_INPUT_ITEMS,
  MAX_OUTPUT_ITEMS,
} from '../services/deviceModel';
import type { ChannelRef, DeviceModel } from '../services/deviceModel';
import { summarisePointRows, toChannelStates } from '../services/faceplateBinding';
import type { ChannelState } from '../services/faceplateBinding';
import { writeOutputPoint } from '../services/outputWriteService';
import { useDeviceModel } from './useDeviceModel';
import type { DeviceModelRule, DeviceModelSource } from './useDeviceModel';
import { useDevicePoints } from './useDevicePoints';
import { useDevicePortActivity } from './useDevicePortActivity';
import type { PortActivityState } from './useDevicePortActivity';

export interface UseDeviceFaceplateOptions {
  online: boolean;
  writesBlocked?: boolean;
}

export interface FaceplateDiagnostics {
  modelSource: DeviceModelSource | null;
  /** Which rule produced the counts: mini_type / product_class / name / default. */
  rule: DeviceModelRule;
  /** One-line explanation (what was read, what matched, why it fell back). */
  detail: string;
  /** Counts are the default T3-BB fallback, not the device's own. */
  isFallback: boolean;
  /** mini_type byte read from the device (null when not read / read failed). */
  miniType: number | null;
  miniTypeName: string | null;
  fw: string | null;
  maxIn: number | null;
  maxOut: number | null;
  productClassId: number | null;
  /** "88 PM_ESP32_T3_SERIES" style label for the device record's class id. */
  productClassLabel: string | null;
  productClassNote: string | null;
  productName: string | null;
  nameShowOnTree: string | null;
  showLabelName: string | null;
  /** Settings read: was it attempted, did it return the 400-byte block, what error. */
  settingsTried: boolean;
  settingsOk: boolean;
  settingsError: string | null;
  settingsTarget: { panelId: number | null; objectInstance: number | null };
  modelLabel: string | null;
  inCount: number;
  doCount: number;
  aoCount: number;
  channelMapSummary: string;
  /** Point rows loaded from the database. */
  inputRows: number;
  outputRows: number;
  inputRange: string | null;
  outputRange: string | null;
  /** Channels that found a point row. */
  channelsMatched: number;
  channelsTotal: number;
  lastUpdated: Date | null;
  loading: boolean;
  syncing: boolean;
  error: string | null;
}

export interface DeviceFaceplateBinding {
  model: DeviceModel;
  modelSource: DeviceModelSource | null;
  channels: ChannelRef[];
  states: Record<string, ChannelState>;
  /** How the model / channel map / point rows resolved — shown on Home to verify the binding. */
  diagnostics: FaceplateDiagnostics;
  loading: boolean;
  syncing: boolean;
  error: string | null;
  lastUpdated: Date | null;
  /** Digital outputs that are ON, or null when there is no output data. */
  outputsOn: number | null;
  outputsTotal: number | null;
  /** Channel whose write is in flight (rocker shows a busy cursor). */
  writingChannel: string | null;
  /** COM port TX / RX activity (MISC counters) for the port block on the drawing. */
  portActivity: PortActivityState;
  refresh: (options?: { fromDevice?: boolean }) => Promise<void>;
  /** Toggle a digital output; returns the new value (true = ON). Throws when not writable. */
  toggleOutput: (channelId: string) => Promise<boolean>;
}

const EMPTY_STATES: Record<string, ChannelState> = {};

export function useDeviceFaceplate(
  device: DeviceInfo | null,
  options: UseDeviceFaceplateOptions
): DeviceFaceplateBinding {
  const { online, writesBlocked } = options;
  const subDevice =
    !!device && Number(device.parentSerialNumber ?? device.noteParentSerialNumber ?? 0) > 0;

  const modelState = useDeviceModel(device);
  const model = modelState.model;

  // Read only the rows the model draws (T3-BB: IN 0..31, OUT 0..23).
  const inputEndIndex =
    model && model.inCount > 0 ? Math.min(model.inCount, MAX_INPUT_ITEMS) - 1 : undefined;
  const outputCount = model ? model.doCount + model.aoCount : 0;
  const outputEndIndex =
    model && outputCount > 0 ? Math.min(outputCount, MAX_OUTPUT_ITEMS) - 1 : undefined;

  const points = useDevicePoints(device, { online, inputEndIndex, outputEndIndex });
  const { patchOutput } = points;
  const [portRefreshKey, setPortRefreshKey] = useState(0);
  const portActivity = useDevicePortActivity(device, { online, refreshKey: portRefreshKey });

  const channels = useMemo(() => (model ? buildChannelMap(model) : []), [model]);

  const states = useMemo(
    () =>
      channels.length === 0
        ? EMPTY_STATES
        : toChannelStates(channels, points.inputs, points.outputs, {
            online,
            writesBlocked,
            subDevice,
          }),
    [channels, points.inputs, points.outputs, online, writesBlocked, subDevice]
  );

  const outputsTotal = useMemo(() => {
    const total = Object.values(states).filter((state) => state.kind === 'DO').length;
    return total > 0 ? total : null;
  }, [states]);

  const outputsOn = useMemo(() => {
    if (outputsTotal == null) return null;
    return Object.values(states).filter((state) => state.kind === 'DO' && state.on).length;
  }, [states, outputsTotal]);

  const [writingChannel, setWritingChannel] = useState<string | null>(null);

  const toggleOutput = useCallback(
    async (channelId: string): Promise<boolean> => {
      if (!device) throw new Error('No device selected');
      const state = states[channelId];
      if (!state || state.kind !== 'DO') throw new Error(`${channelId} is not a digital output`);
      if (!state.writable || !state.row) {
        throw new Error(state.readOnlyReason || `${channelId} is read-only`);
      }

      const nextOn = !state.on;
      setWritingChannel(channelId);
      try {
        await writeOutputPoint({
          serialNumber: device.serialNumber,
          index: state.index,
          // Engineering value: the firmware multiplies by 1000 (Action 16).
          value: nextOn ? 1 : 0,
          // Switching an output by hand puts it in Manual, like the Outputs page switch.
          autoManual: 1,
          row: state.row,
        });
        patchOutput(state.index, {
          fValue: nextOn ? '1000' : '0',
          autoManual: '1',
        });
        return nextOn;
      } finally {
        setWritingChannel(null);
      }
    },
    [device, states, patchOutput]
  );

  const { refresh: refreshModel } = modelState;
  const { refresh: refreshPoints } = points;
  const refresh = useCallback(
    async (refreshOptions?: { fromDevice?: boolean }): Promise<void> => {
      refreshModel();
      setPortRefreshKey((key) => key + 1);
      await refreshPoints(refreshOptions);
    },
    [refreshModel, refreshPoints]
  );

  const typeInfo = modelState.typeInfo;
  const inputSummary = summarisePointRows(points.inputs, 'input');
  const outputSummary = summarisePointRows(points.outputs, 'output');
  const classInfo = getProductClassInfo(device?.productClassId ?? null);
  const diagnostics: FaceplateDiagnostics = {
    modelSource: modelState.source,
    rule: modelState.resolution.rule,
    detail: modelState.resolution.detail,
    isFallback: modelState.resolution.isFallback,
    miniType: typeInfo ? typeInfo.miniType : null,
    miniTypeName: typeInfo ? getMiniTypeDisplayName(typeInfo.miniType) : null,
    fw: typeInfo ? `${typeInfo.fwMain}.${typeInfo.fwSub}` : null,
    maxIn: typeInfo && typeInfo.maxIn > 0 ? typeInfo.maxIn : null,
    maxOut: typeInfo && typeInfo.maxOut > 0 ? typeInfo.maxOut : null,
    productClassId: device?.productClassId ?? null,
    productClassLabel: classInfo
      ? `${device?.productClassId} ${classInfo.constant}`
      : device?.productClassId != null
        ? String(device.productClassId)
        : null,
    productClassNote: classInfo?.note ?? null,
    productName: device?.productName ?? null,
    nameShowOnTree: device?.nameShowOnTree ?? null,
    showLabelName: device?.showLabelName ?? null,
    settingsTried: modelState.attempt.tried,
    settingsOk: modelState.attempt.ok,
    settingsError: modelState.attempt.error,
    settingsTarget: {
      panelId: modelState.attempt.panelId,
      objectInstance: modelState.attempt.objectInstance,
    },
    modelLabel: model.label,
    inCount: model.inCount,
    doCount: model.doCount,
    aoCount: model.aoCount,
    channelMapSummary: describeChannelMap(model),
    inputRows: inputSummary.count,
    outputRows: outputSummary.count,
    inputRange: inputSummary.range,
    outputRange: outputSummary.range,
    channelsMatched: Object.values(states).filter((state) => state.hasRow).length,
    channelsTotal: channels.length,
    lastUpdated: points.lastUpdated,
    loading: modelState.loading || points.loading,
    syncing: points.syncing,
    error: points.error ?? modelState.error,
  };

  return {
    model,
    modelSource: modelState.source,
    channels,
    states,
    diagnostics,
    loading: points.loading || modelState.loading,
    syncing: points.syncing,
    error: points.error ?? modelState.error,
    lastUpdated: points.lastUpdated,
    outputsOn,
    outputsTotal,
    writingChannel,
    portActivity,
    refresh,
    toggleOutput,
  };
}
