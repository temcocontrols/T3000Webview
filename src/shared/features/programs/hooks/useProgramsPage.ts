/**
 * Shared Programs Page Hook
 * Fetch + refresh + field writes for the program table.
 * Used by the phone pages; the desktop page keeps its own inline editor.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { useDeviceTreeStore } from '@t3-react/features/devices/store/deviceTreeStore';
import { PanelDataRefreshService } from '@t3-react/shared/services/panelDataRefreshService';
import { useStatusBarStore } from '@t3-react/store/statusBarStore';
import { fetchPrograms, programIndexOf, programUpdatePayload, putProgram } from '../services/programApi';
import type { ProgramChange } from '../services/programApi';
import type { ProgramPoint } from '../types/program.types';

export const useProgramsPage = () => {
  const { selectedDevice } = useDeviceTreeStore();
  const setMessage = useStatusBarStore((state) => state.setMessage);

  const [programs, setPrograms] = useState<ProgramPoint[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [readFromDevice, setReadFromDevice] = useState(false);
  const requestedRef = useRef(false);

  const load = useCallback(async () => {
    if (!selectedDevice) {
      setPrograms([]);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      setPrograms(await fetchPrograms(selectedDevice.serialNumber));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : 'Failed to load programs');
    } finally {
      setLoading(false);
      setReadFromDevice(true);
    }
  }, [selectedDevice]);

  // Switching device drops the previous panel's rows.
  useEffect(() => {
    setPrograms([]);
    requestedRef.current = false;
    setReadFromDevice(false);
  }, [selectedDevice?.serialNumber]);

  useEffect(() => {
    void load();
  }, [load]);

  const refreshFromDevice = useCallback(async () => {
    if (!selectedDevice) return;
    setRefreshing(true);
    setError(null);
    setMessage('Reading programs from the device...', 'info');
    try {
      await PanelDataRefreshService.refreshAllPrograms(selectedDevice.serialNumber);
      setMessage('Programs read from the device', 'success');
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : 'Failed to refresh from device';
      setError(message);
      setMessage(message, 'error');
    } finally {
      await load();
      setRefreshing(false);
    }
  }, [selectedDevice, load, setMessage]);

  // First visit to an empty database reads the panel once, like the desktop page.
  useEffect(() => {
    if (!selectedDevice || loading || !readFromDevice || requestedRef.current) return;
    requestedRef.current = true;
    if (programs.length > 0) return;
    void refreshFromDevice();
  }, [selectedDevice, loading, readFromDevice, programs.length, refreshFromDevice]);

  /**
   * Write one field and mirror it in the list. The route takes the whole record,
   * so the untouched fields travel with the current row's values.
   */
  const updateProgram = useCallback(
    async (
      index: number,
      change: ProgramChange,
      optimistic: Partial<ProgramPoint>
    ): Promise<boolean> => {
      if (!selectedDevice) return false;
      const current = programs.find((row) => programIndexOf(row.programId) === index);
      if (!current) return false;

      try {
        await putProgram(
          selectedDevice.serialNumber,
          index,
          programUpdatePayload(current, change)
        );
        setPrograms((rows) =>
          rows.map((row) => (programIndexOf(row.programId) === index ? { ...row, ...optimistic } : row))
        );
        return true;
      } catch (caught) {
        const message = caught instanceof Error ? caught.message : 'Failed to update program';
        setError(message);
        setMessage(message, 'error');
        return false;
      }
    },
    [programs, selectedDevice, setMessage]
  );

  return {
    programs,
    loading,
    error,
    refreshing,
    selectedDevice,
    reload: load,
    refreshFromDevice,
    updateProgram,
  };
};
