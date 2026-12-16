/**
 * useDeviceModel — resolve the hardware model of the device being viewed.
 *
 * 1. The device record (product class id + product name) gives a provisional
 *    model immediately, so the faceplate never waits for the serial read.
 * 2. The settings block (Action 17 / entryType 98, cached) gives `mini_type`,
 *    which is the firmware's own device type and wins over the record match.
 * 3. When nothing matches, the faceplate still draws the default T3-BB layout
 *    (`DEFAULT_FALLBACK_MODEL`, `isFallback: true`) and `resolution.detail`
 *    explains what was read and why it did not match.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { DeviceInfo } from '../types/device';
import {
  DEFAULT_FALLBACK_MODEL,
  getMiniTypeDisplayName,
  getProductClassInfo,
  matchDeviceModel,
} from '../services/deviceModel';
import type { DeviceModel, DeviceModelInput, DeviceModelMatch } from '../services/deviceModel';
import {
  clearDeviceTypeCache,
  getCachedDeviceTypeInfo,
  readDeviceTypeInfo,
} from '../services/deviceTypeApi';
import type { DeviceTypeInfo } from '../services/deviceTypeApi';

export type DeviceModelSource = 'settings' | 'device-record';

/** Which rule produced the counts on the drawing. */
export type DeviceModelRule = 'mini_type' | 'product_class' | 'name' | 'default';

export interface DeviceModelResolution {
  rule: DeviceModelRule;
  /** One-line explanation of what was read and what matched (or did not). */
  detail: string;
  /** True when the counts are the default T3-BB fallback, not the device's own. */
  isFallback: boolean;
}

export interface DeviceModelAttempt {
  tried: boolean;
  ok: boolean;
  error: string | null;
  panelId: number | null;
  objectInstance: number | null;
}

export interface UseDeviceModelResult {
  model: DeviceModel;
  source: DeviceModelSource | null;
  /** Raw settings bytes actually read for this device (null when not read / read failed). */
  typeInfo: DeviceTypeInfo | null;
  resolution: DeviceModelResolution;
  attempt: DeviceModelAttempt;
  loading: boolean;
  error: string | null;
  refresh: () => void;
}

interface InfoState {
  serial: number;
  info: DeviceTypeInfo;
}

function recordInput(device: DeviceInfo | null): DeviceModelInput {
  if (!device) return {};
  return {
    productClassId: device.productClassId,
    productName: device.productName,
    nameShowOnTree: device.nameShowOnTree,
    showLabelName: device.showLabelName,
  };
}

function describeRule(match: DeviceModelMatch, input: DeviceModelInput): string {
  const model = match.model;
  if (match.rule === 'mini_type') {
    const name = model.miniType != null ? getMiniTypeDisplayName(model.miniType) : '';
    const dynamic =
      input.maxIn || input.maxOut
        ? ` · max_in ${input.maxIn ?? 0} / max_out ${input.maxOut ?? 0} (fw ${input.fwMain ?? 0}.${input.fwSub ?? 0})`
        : '';
    return `mini_type ${model.miniType} (${name}) matched PRODUCT_* → ${model.label}${dynamic}`;
  }
  if (match.rule === 'product_class') {
    const info = getProductClassInfo(model.productClassId);
    const cls = info ? `${model.productClassId} ${info.constant}` : String(model.productClassId ?? '—');
    return `class ${cls} matched PM_* → ${model.label}`;
  }
  return `product name matched /${match.pattern ?? '?'}/ → ${model.label}`;
}

function describeUnresolved(
  input: DeviceModelInput,
  info: DeviceTypeInfo | null,
  error: string | null
): string {
  const parts: string[] = [];
  if (error) parts.push(`settings read failed (${error})`);
  else if (info) parts.push(`settings read ok, mini_type ${info.miniType} (${getMiniTypeDisplayName(info.miniType)}) not in PRODUCT_*`);
  else parts.push('settings not read');

  const classInfo = getProductClassInfo(input.productClassId);
  if (input.productClassId != null) {
    parts.push(
      classInfo
        ? `class ${input.productClassId} ${classInfo.constant}${classInfo.note ? ` (${classInfo.note})` : ''}`
        : `class ${input.productClassId} (unknown PM_*)`
    );
  } else {
    parts.push('no product class id');
  }

  const names = [input.productName, input.nameShowOnTree, input.showLabelName]
    .filter((part): part is string => typeof part === 'string' && part.trim().length > 0)
    .map((part) => `"${part}"`);
  parts.push(names.length > 0 ? `names ${names.join(' / ')} matched no pattern` : 'no product name');

  return `${parts.join(' · ')} → using the default T3-BB layout`;
}

export function useDeviceModel(device: DeviceInfo | null): UseDeviceModelResult {
  const serial = device?.serialNumber ?? null;
  const panelId = device ? (device.panelNumber ?? device.panelId) : undefined;
  const objectInstance = device?.objectInstance;

  const [infoState, setInfoState] = useState<InfoState | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [nonce, setNonce] = useState(0);
  const requestRef = useRef(0);

  const info = infoState && infoState.serial === serial ? infoState.info : null;

  useEffect(() => {
    if (serial == null) {
      setLoading(false);
      setError(null);
      return;
    }

    const cached = getCachedDeviceTypeInfo(serial);
    if (cached) {
      setInfoState({ serial, info: cached });
      setError(null);
      setLoading(false);
      return;
    }

    let cancelled = false;
    const requestId = ++requestRef.current;
    setError(null);
    setLoading(true);

    readDeviceTypeInfo(serial, { panelId, objectInstance })
      .then((next) => {
        if (cancelled || requestId !== requestRef.current) return;
        setInfoState({ serial, info: next });
      })
      .catch((err: unknown) => {
        if (cancelled || requestId !== requestRef.current) return;
        // Keep the model resolved from the device record; only report the read failure.
        setInfoState(null);
        setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (cancelled || requestId !== requestRef.current) return;
        setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [serial, panelId, objectInstance, nonce]);

  const record = useMemo(() => recordInput(device), [device]);

  const settingsInput = useMemo<DeviceModelInput>(
    () =>
      info
        ? {
            ...record,
            miniType: info.miniType,
            fwMain: info.fwMain,
            fwSub: info.fwSub,
            maxIn: info.maxIn,
            maxOut: info.maxOut,
          }
        : record,
    [record, info]
  );

  const settingsMatch = useMemo<DeviceModelMatch | null>(
    () => (device && info ? matchDeviceModel(settingsInput) : null),
    [device, info, settingsInput]
  );
  const recordMatch = useMemo<DeviceModelMatch | null>(
    () => (device ? matchDeviceModel(record) : null),
    [device, record]
  );

  const match = settingsMatch ?? recordMatch;

  const model: DeviceModel = match?.model ?? DEFAULT_FALLBACK_MODEL;

  const resolution: DeviceModelResolution = match
    ? {
        rule: match.rule,
        detail: describeRule(match, settingsMatch ? settingsInput : record),
        isFallback: false,
      }
    : {
        rule: 'default',
        detail: device ? describeUnresolved(settingsInput, info, error) : 'no device selected',
        isFallback: true,
      };

  const source: DeviceModelSource | null = settingsMatch
    ? 'settings'
    : recordMatch
      ? 'device-record'
      : null;

  const attempt: DeviceModelAttempt = {
    tried: serial != null && (info != null || error != null),
    ok: info != null,
    error,
    panelId: panelId ?? null,
    objectInstance: objectInstance ?? null,
  };

  const refresh = useCallback(() => {
    if (serial != null) clearDeviceTypeCache(serial);
    setNonce((n) => n + 1);
  }, [serial]);

  return { model, source, typeInfo: info, resolution, attempt, loading, error, refresh };
}
