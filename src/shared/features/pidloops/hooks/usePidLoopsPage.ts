/**
 * Shared PID Loops Page Hook
 *
 * Reads the 16 loop slots from the device (Action 17, entryType BAC_PID) and
 * keeps the input/variable labels so Input / Setpoint read as point names.
 * Writes go through the same Action 16 service the desktop grid uses, so one
 * field is all a write carries (the C++ patches it onto the record it holds).
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { useDeviceTreeStore } from '@t3-react/features/devices/store/deviceTreeStore';
import { PanelDataRefreshService } from '@t3-react/shared/services/panelDataRefreshService';
import { useStatusBarStore } from '@t3-react/store/statusBarStore';
import {
  PID_LOOP_COUNT,
  emptyPidLoops,
  toPidLoop,
  writePidLoop,
  type PidLoop,
  type PidLoopPatch,
} from '@t3-react/features/pidloops/services/pidLoopService';
import { describePoint, loadPointBook, type PointBook } from '../pidLoopPoints';

const panelIdOf = (device: { panelNumber?: number; panelId?: number } | null | undefined): number =>
  device ? (device.panelNumber ?? device.panelId ?? 0) : 0;

export const usePidLoopsPage = () => {
  const { selectedDevice } = useDeviceTreeStore();
  const setMessage = useStatusBarStore((state) => state.setMessage);

  const [loops, setLoops] = useState<PidLoop[]>(() => emptyPidLoops());
  const [book, setBook] = useState<PointBook>({ inputs: new Map(), variables: new Map() });
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [readFromDevice, setReadFromDevice] = useState(false);
  const requestedRef = useRef(false);

  const loadFromDevice = useCallback(async () => {
    if (!selectedDevice) {
      setLoops(emptyPidLoops());
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const result = await PanelDataRefreshService.refreshFromDevice({
        serialNumber: selectedDevice.serialNumber,
        type: 'pidloop',
        panelId: panelIdOf(selectedDevice),
        objectInstance: selectedDevice.objectInstance,
        endIndex: PID_LOOP_COUNT - 1,
      });

      const rows = emptyPidLoops();
      (result.items ?? []).forEach((raw, position) => {
        const loop = toPidLoop(raw, position);
        if (loop.index >= 0 && loop.index < PID_LOOP_COUNT) rows[loop.index] = loop;
      });
      setLoops(rows);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : 'Failed to load PID loops');
      setLoops(emptyPidLoops());
    } finally {
      setLoading(false);
      setReadFromDevice(true);
    }
  }, [selectedDevice]);

  const loadPoints = useCallback(async () => {
    if (!selectedDevice) {
      setBook({ inputs: new Map(), variables: new Map() });
      return;
    }
    setBook(await loadPointBook(selectedDevice.serialNumber));
  }, [selectedDevice]);

  // Switching device drops the previous panel's loops and labels.
  useEffect(() => {
    setLoops(emptyPidLoops());
    setBook({ inputs: new Map(), variables: new Map() });
    requestedRef.current = false;
    setReadFromDevice(false);
  }, [selectedDevice?.serialNumber]);

  useEffect(() => {
    if (!selectedDevice) return;
    void loadPoints();
    void loadFromDevice();
  }, [selectedDevice?.serialNumber, loadPoints, loadFromDevice]);

  const refreshFromDevice = useCallback(async () => {
    if (!selectedDevice) return;
    setRefreshing(true);
    setError(null);
    setMessage('Reading PID loops from the device...', 'info');
    try {
      await loadPoints();
      await loadFromDevice();
      setMessage('PID loops read from the device', 'success');
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : 'Failed to refresh from device';
      setError(message);
      setMessage(message, 'error');
    } finally {
      setRefreshing(false);
    }
  }, [selectedDevice, loadPoints, loadFromDevice, setMessage]);

  /** Input / Setpoint names for a loop, from the device's own point labels. */
  const pointOf = useCallback(
    (row: PidLoop) => ({
      input: describePoint(book, row.inputPanel, row.inputType, row.inputNumber),
      setpoint: describePoint(book, row.setpointPanel, row.setpointType, row.setpointNumber),
    }),
    [book]
  );

  /** Write one field of a loop and mirror it locally. */
  const updateLoop = useCallback(
    async (row: PidLoop, patch: PidLoopPatch, local: Partial<PidLoop>): Promise<boolean> => {
      if (!selectedDevice) return false;
      try {
        await writePidLoop(selectedDevice.serialNumber, panelIdOf(selectedDevice), row.index, patch);
        setLoops((prev) => prev.map((item) => (item.index === row.index ? { ...item, ...local } : item)));
        return true;
      } catch (caught) {
        const message = caught instanceof Error ? caught.message : 'The write failed.';
        setError(message);
        setMessage(message, 'error');
        return false;
      }
    },
    [selectedDevice, setMessage]
  );

  return {
    loops,
    book,
    loading,
    error,
    refreshing,
    selectedDevice,
    pointOf,
    reload: loadFromDevice,
    refreshFromDevice,
    updateLoop,
  };
};
