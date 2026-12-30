/**
 * Shared Alarms Page Hook
 * Contains fetch + refresh business logic for Alarms page
 * Used by both Desktop and Mobile versions
 */

import { useState, useEffect, useCallback, useRef } from 'react';
import { useDeviceTreeStore } from '@t3-react/features/devices/store/deviceTreeStore';
import { API_BASE_URL } from '@t3-react/config/constants';
import { AlarmRefreshApi } from '@t3-react/features/alarms/services/alarmRefreshApi';
import { Alarm } from '../types/alarm.types';

const ALARM_TIME_MIN = 1420041600; // 2015-01-01
const ALARM_TIME_MAX = 2051193600; // 2035-01-01

const formatAlarmTime = (value: any): string => {
  const unixSeconds = Number(value ?? 0);
  if (!unixSeconds || unixSeconds < ALARM_TIME_MIN || unixSeconds > ALARM_TIME_MAX) return '';
  const date = new Date(unixSeconds * 1000);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(date.getFullYear() % 100)}/${pad(date.getMonth() + 1)}/${pad(date.getDate())} ` +
    `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
};

const isSet = (value: any): boolean => {
  if (typeof value === 'number') return value !== 0;
  if (typeof value === 'boolean') return value;
  const text = String(value ?? '').trim().toLowerCase();
  return text === '1' || text === 'true' || text === 'yes' || text === 'ack' || text === 'done';
};

/** ALARM_LOG row (16-record panel alarm log) -> shared Alarm card shape. */
const rowToAlarm = (row: any, position: number): Alarm | null => {
  if (!isSet(row.Alarm ?? row.alarm)) return null;
  const index = Number(row.Alarm_index ?? row.alarmIndex ?? row.alarm_index ?? position);
  return {
    alarm_id: String((Number.isFinite(index) ? index : position) + 1),
    panel: String(row.Panel ?? row.panel ?? ''),
    message: String(row.Message ?? row.message ?? ''),
    time_stamp: formatAlarmTime(row.Alarm_time ?? row.alarmTime ?? row.alarm_time ?? row.time),
    acknowledged: isSet(row.Acknowledged ?? row.acknowledged) ? '1' : '0',
    status: isSet(row.Restored ?? row.restored) ? 'Yes' : '0',
  };
};

export const useAlarmsPage = () => {
  const { selectedDevice } = useDeviceTreeStore();

  const [alarms, setAlarms] = useState<Alarm[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [refreshingItems, setRefreshingItems] = useState<Set<string>>(new Set());
  const [autoRefreshed, setAutoRefreshed] = useState(false);
  const hasAutoRefreshedRef = useRef(false);

  const fetchAlarms = useCallback(async () => {
    if (!selectedDevice) {
      setAlarms([]);
      return;
    }

    setLoading(true);
    setError(null);

    try {
      const response = await fetch(
        `${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/table/ALARM_LOG`
      );

      if (!response.ok) throw new Error('Failed to fetch alarms');

      const result = await response.json();
      const rows: any[] = result.data || [];
      const mapped = rows
        .map((row, position) => rowToAlarm(row, position))
        .filter((alarm): alarm is Alarm => alarm !== null);
      setAlarms(mapped);
    } catch (err) {
      console.error('[useAlarmsPage] Error fetching alarms:', err);
      setError(err instanceof Error ? err.message : 'Failed to fetch alarms');
      setAlarms([]);
    } finally {
      setLoading(false);
    }
  }, [selectedDevice]);

  // Reset state and re-fetch when device changes
  useEffect(() => {
    setAutoRefreshed(false);
    hasAutoRefreshedRef.current = false;
    fetchAlarms();
  }, [fetchAlarms]);

  // Auto-refresh from device on page load
  useEffect(() => {
    if (loading || !selectedDevice || autoRefreshed || hasAutoRefreshedRef.current) return;

    const checkAndRefresh = async () => {
      hasAutoRefreshedRef.current = true;
      try {
        await AlarmRefreshApi.refreshAllFromDevice(selectedDevice.serialNumber);
        await fetchAlarms();
        setAutoRefreshed(true);
      } catch (err) {
        console.error('[useAlarmsPage] Auto-refresh failed:', err);
      }
    };

    checkAndRefresh();
  }, [loading, selectedDevice, autoRefreshed, fetchAlarms]);

  const handleRefresh = async () => {
    setRefreshing(true);
    await fetchAlarms();
    setRefreshing(false);
  };

  const handleRefreshFromDevice = async () => {
    if (!selectedDevice) return;

    setRefreshing(true);
    setError(null);

    try {
      await AlarmRefreshApi.refreshAllFromDevice(selectedDevice.serialNumber);
      await fetchAlarms();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to refresh from device');
    } finally {
      setRefreshing(false);
    }
  };

  const handleRefreshSingleAlarm = async (alarm: Alarm) => {
    if (!selectedDevice || !alarm.alarm_id) return;

    const alarmKey = alarm.alarm_id;
    setRefreshingItems(prev => new Set(prev).add(alarmKey));

    try {
      await AlarmRefreshApi.refreshSingleFromDevice(
        selectedDevice.serialNumber,
        parseInt(alarm.alarm_id)
      );
      await fetchAlarms();
    } catch (err) {
      console.error(`[useAlarmsPage] Failed to refresh alarm ${alarm.alarm_id}:`, err);
    } finally {
      setRefreshingItems(prev => {
        const newSet = new Set(prev);
        newSet.delete(alarmKey);
        return newSet;
      });
    }
  };

  return {
    alarms,
    loading,
    error,
    refreshing,
    refreshingItems,
    selectedDevice,
    handleRefresh,
    handleRefreshFromDevice,
    handleRefreshSingleAlarm,
  };
};
