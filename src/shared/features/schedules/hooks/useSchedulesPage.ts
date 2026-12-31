/**
 * Shared Schedules Page Hook
 * Fetch + refresh + field writes for the schedule table.
 * Used by the phone pages; the desktop page keeps its own inline editor.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { useDeviceTreeStore } from '@t3-react/features/devices/store/deviceTreeStore';
import { PanelDataRefreshService } from '@t3-react/shared/services/panelDataRefreshService';
import { useStatusBarStore } from '@t3-react/store/statusBarStore';
import { fetchSchedules, putScheduleField, scheduleIndexOf } from '../services/scheduleApi';
import type { SchedulePoint } from '../types/schedule.types';

export const useSchedulesPage = () => {
  const { selectedDevice } = useDeviceTreeStore();
  const setMessage = useStatusBarStore((state) => state.setMessage);

  const [schedules, setSchedules] = useState<SchedulePoint[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [readFromDevice, setReadFromDevice] = useState(false);
  const requestedRef = useRef(false);

  const load = useCallback(async () => {
    if (!selectedDevice) {
      setSchedules([]);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      setSchedules(await fetchSchedules(selectedDevice.serialNumber));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : 'Failed to load schedules');
    } finally {
      setLoading(false);
      setReadFromDevice(true);
    }
  }, [selectedDevice]);

  // Switching device drops the previous panel's rows.
  useEffect(() => {
    setSchedules([]);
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
    setMessage('Reading schedules from the device...', 'info');
    try {
      await PanelDataRefreshService.refreshAllSchedules(selectedDevice.serialNumber);
      setMessage('Schedules read from the device', 'success');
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
    if (schedules.length > 0) return;
    void refreshFromDevice();
  }, [selectedDevice, loading, readFromDevice, schedules.length, refreshFromDevice]);

  /** Write one field to the device and mirror it in the list. */
  const updateSchedule = useCallback(
    async (
      index: number,
      payload: Record<string, string | number>,
      optimistic: Partial<SchedulePoint>
    ): Promise<boolean> => {
      if (!selectedDevice) return false;
      try {
        await putScheduleField(selectedDevice.serialNumber, index, payload);
        setSchedules((rows) =>
          rows.map((row) => (scheduleIndexOf(row.scheduleId) === index ? { ...row, ...optimistic } : row))
        );
        return true;
      } catch (caught) {
        const message = caught instanceof Error ? caught.message : 'Failed to update schedule';
        setError(message);
        setMessage(message, 'error');
        return false;
      }
    },
    [selectedDevice, setMessage]
  );

  return {
    schedules,
    loading,
    error,
    refreshing,
    selectedDevice,
    reload: load,
    refreshFromDevice,
    updateSchedule,
  };
};
