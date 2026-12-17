/**
 * useDevicePoints — the input/output point rows that feed the faceplate.
 *
 * Flow for the selected device (see Documentation/faceplate/04-binding-design.md):
 *   1. paint from the database   GET /api/t3_device/devices/{sn}/input-points | output-points
 *   2. read live values          PanelDataRefreshService.refreshFromDevice (Action 17, saves to DB)
 *   3. re-read the database rows that the refresh just saved
 *   4. poll while the faceplate is mounted (FACEPLATE_POLL_MS)
 *
 * Offline: step 2/4 are skipped and the last database values stay on screen.
 * Sub-devices (non-zero parent serial): their points are managed by the parent, so
 * only the database rows are shown (same rule as the Inputs / Outputs pages).
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { API_BASE_URL } from '@t3-react/config/constants';
import type { DeviceInfo } from '../types/device';
import { PanelDataRefreshService } from '../services/panelDataRefreshService';
import { pointRowIndex } from '../services/faceplateBinding';
import type { FaceplatePointRow } from '../services/faceplateBinding';

/** Poll interval while the faceplate is mounted (D15). */
export const FACEPLATE_POLL_MS = 10_000;
/** After a device read fails (e.g. serial/panel mismatch) retry only once a minute. */
const DEVICE_FAIL_RETRY_MS = 60_000;

export interface UseDevicePointsOptions {
  online: boolean;
  /** Poll the device while mounted (default true). */
  poll?: boolean;
  /** Last input row index to read (0-based). Omit to read the whole table. */
  inputEndIndex?: number;
  /** Last output row index to read (0-based). Omit to read the whole table. */
  outputEndIndex?: number;
}

export interface UseDevicePointsResult {
  inputs: FaceplatePointRow[];
  outputs: FaceplatePointRow[];
  /** First database paint for the current device is still running. */
  loading: boolean;
  /** A live read from the device (Action 17) is in flight. */
  syncing: boolean;
  error: string | null;
  lastUpdated: Date | null;
  refresh: (options?: { fromDevice?: boolean }) => Promise<void>;
  patchOutput: (index: number, patch: Partial<FaceplatePointRow>) => void;
}

interface PointRows {
  inputs: FaceplatePointRow[];
  outputs: FaceplatePointRow[];
}

async function loadRowsFromDb(serialNumber: number): Promise<PointRows> {
  const [inputRes, outputRes] = await Promise.all([
    fetch(`${API_BASE_URL}/api/t3_device/devices/${serialNumber}/input-points`),
    fetch(`${API_BASE_URL}/api/t3_device/devices/${serialNumber}/output-points`),
  ]);
  const inputJson: any = inputRes.ok ? await inputRes.json().catch(() => null) : null;
  const outputJson: any = outputRes.ok ? await outputRes.json().catch(() => null) : null;
  return {
    inputs: Array.isArray(inputJson?.input_points) ? (inputJson.input_points as FaceplatePointRow[]) : [],
    outputs: Array.isArray(outputJson?.output_points)
      ? (outputJson.output_points as FaceplatePointRow[])
      : [],
  };
}

/**
 * Attach the physical HOA switch position (`hw_switch_status`) from the Action 17
 * output rows — the database output table has no column for it.
 */
function withHwSwitch(
  rows: FaceplatePointRow[],
  deviceItems: Array<Record<string, any>> | undefined
): FaceplatePointRow[] {
  if (!deviceItems || deviceItems.length === 0) return rows;
  const byIndex = new Map<number, string>();
  for (const item of deviceItems) {
    const index = Number(item.index ?? item.outputIndex);
    const hw = item.hw_switch_status ?? item.hwSwitchStatus;
    if (Number.isFinite(index) && hw !== undefined && hw !== null) {
      byIndex.set(index, String(hw));
    }
  }
  if (byIndex.size === 0) return rows;
  return rows.map((row) => {
    const index = pointRowIndex(row, 'output');
    const hw = index != null ? byIndex.get(index) : undefined;
    return hw != null ? { ...row, hwSwitchStatus: hw } : row;
  });
}

export function useDevicePoints(
  device: DeviceInfo | null,
  options: UseDevicePointsOptions
): UseDevicePointsResult {
  const online = options.online;
  const poll = options.poll ?? true;
  const serial = device?.serialNumber ?? null;
  const panelId = device ? (device.panelNumber ?? device.panelId) : undefined;
  const objectInstance = device?.objectInstance;
  // Same rule as features/devices/lib/deviceSupport.ts isSubDevice (kept local to
  // respect the layer boundary: shared may not import features).
  const subDevice =
    !!device && Number(device.parentSerialNumber ?? device.noteParentSerialNumber ?? 0) > 0;

  const [inputs, setInputs] = useState<FaceplatePointRow[]>([]);
  const [outputs, setOutputs] = useState<FaceplatePointRow[]>([]);
  const [loading, setLoading] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [lastUpdated, setLastUpdated] = useState<Date | null>(null);

  const serialRef = useRef<number | null>(serial);
  const onlineRef = useRef(online);
  const inFlightRef = useRef(false);
  const failUntilRef = useRef(0);
  const endIndexRef = useRef<{ input?: number; output?: number }>({
    input: options.inputEndIndex,
    output: options.outputEndIndex,
  });

  useEffect(() => {
    onlineRef.current = online;
  }, [online]);

  useEffect(() => {
    endIndexRef.current = { input: options.inputEndIndex, output: options.outputEndIndex };
  }, [options.inputEndIndex, options.outputEndIndex]);

  /** Read live values from the device (Action 17) and re-read the rows it saved. */
  const syncFromDevice = useCallback(
    async (targetSerial: number, force = false): Promise<void> => {
      if (inFlightRef.current) return;
      // Failed last time (device not loaded in T3000, offline…) — retry once a minute
      // instead of every poll so the console/FFI are not hammered.
      if (!force && Date.now() < failUntilRef.current) return;
      inFlightRef.current = true;
      setSyncing(true);
      try {
        const base = {
          serialNumber: targetSerial,
          panelId,
          objectInstance,
          // The faceplate reports failures in the panel + status bar, not the console.
          quiet: true,
        };
        await PanelDataRefreshService.refreshFromDevice({
          ...base,
          type: 'input',
          // Read only the rows the faceplate draws (falls back to the full table).
          endIndex: endIndexRef.current.input,
        });
        const outputRefresh = await PanelDataRefreshService.refreshFromDevice({
          ...base,
          type: 'output',
          endIndex: endIndexRef.current.output,
        });
        const rows = await loadRowsFromDb(targetSerial);
        if (serialRef.current !== targetSerial) return;
        failUntilRef.current = 0;
        setInputs(rows.inputs);
        setOutputs(withHwSwitch(rows.outputs, outputRefresh.items));
        setLastUpdated(new Date());
        setError(null);
      } catch (err) {
        if (serialRef.current !== targetSerial) return;
        // Keep the database values on screen — only report the failed read.
        failUntilRef.current = Date.now() + DEVICE_FAIL_RETRY_MS;
        setError(err instanceof Error ? err.message : String(err));
      } finally {
        inFlightRef.current = false;
        setSyncing(false);
      }
    },
    [panelId, objectInstance]
  );

  // Device change: clear, paint from the database, then read the live values.
  useEffect(() => {
    serialRef.current = serial;
    failUntilRef.current = 0;
    setInputs([]);
    setOutputs([]);
    setError(null);
    setLastUpdated(null);
    setSyncing(false);

    if (serial == null) {
      setLoading(false);
      return;
    }

    let cancelled = false;
    setLoading(true);
    (async () => {
      try {
        const rows = await loadRowsFromDb(serial);
        if (cancelled || serialRef.current !== serial) return;
        setInputs(rows.inputs);
        setOutputs(rows.outputs);
        setLastUpdated(new Date());
      } catch (err) {
        if (cancelled || serialRef.current !== serial) return;
        setError(err instanceof Error ? err.message : String(err));
      } finally {
        if (!cancelled && serialRef.current === serial) setLoading(false);
      }

      if (!cancelled && serialRef.current === serial && onlineRef.current && !subDevice) {
        await syncFromDevice(serial);
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [serial, subDevice, panelId, objectInstance, syncFromDevice]);

  // Offline → online: pick up the live values again.
  const prevOnlineRef = useRef(online);
  useEffect(() => {
    const wasOnline = prevOnlineRef.current;
    prevOnlineRef.current = online;
    if (!online || wasOnline) return;
    if (serial == null || subDevice) return;
    failUntilRef.current = 0;
    void syncFromDevice(serial, true);
  }, [online, serial, subDevice, syncFromDevice]);

  // Poll while the faceplate is mounted.
  useEffect(() => {
    if (serial == null || !poll || !online || subDevice) return;
    const id = setInterval(() => {
      void syncFromDevice(serial);
    }, FACEPLATE_POLL_MS);
    return () => clearInterval(id);
  }, [serial, poll, online, subDevice, syncFromDevice]);

  const refresh = useCallback(
    async (refreshOptions?: { fromDevice?: boolean }): Promise<void> => {
      const targetSerial = serialRef.current;
      if (targetSerial == null) return;
      const fromDevice =
        refreshOptions?.fromDevice !== false && onlineRef.current && !subDevice;
      if (fromDevice) {
        // Explicit refresh always retries, even right after a failure.
        failUntilRef.current = 0;
        await syncFromDevice(targetSerial, true);
        return;
      }
      const rows = await loadRowsFromDb(targetSerial);
      if (serialRef.current !== targetSerial) return;
      setInputs(rows.inputs);
      setOutputs(rows.outputs);
      setLastUpdated(new Date());
    },
    [subDevice, syncFromDevice]
  );

  /** Optimistic local patch after a write (the next poll confirms it from the device). */
  const patchOutput = useCallback((index: number, patch: Partial<FaceplatePointRow>): void => {
    setOutputs((prev) =>
      prev.map((row) => (pointRowIndex(row, 'output') === index ? { ...row, ...patch } : row))
    );
  }, []);

  return { inputs, outputs, loading, syncing, error, lastUpdated, refresh, patchOutput };
}
