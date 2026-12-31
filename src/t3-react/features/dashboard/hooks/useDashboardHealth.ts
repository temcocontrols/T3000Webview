/**
 * System health behind the dashboard's attention line: sync health, the active
 * alarm count and the single sentence shown while the system is unhealthy.
 *
 * Kept in one hook so the desktop dashboard and the phone page cannot drift in
 * wording or polling behaviour.
 */
import { useCallback, useEffect, useState } from 'react';
import { API_BASE_URL } from '../../../config/constants';
import { getIniConfig, IniConfig } from '../../database/services/databaseConfigApi';
import { getSyncHealth, SyncHealthData } from '../services/syncHealthApi';

export interface DashboardHealth {
  syncHealth: SyncHealthData | null;
  /** Active alarms across all panels, null while unavailable. */
  alarmCount: number | null;
  /** One-line problem summary, null when everything is healthy. */
  attention: string | null;
  writesBlocked: boolean;
  refresh: () => Promise<void>;
}

export const useDashboardHealth = (): DashboardHealth => {
  const [syncHealth, setSyncHealth] = useState<SyncHealthData | null>(null);
  const [alarmCount, setAlarmCount] = useState<number | null>(null);
  const [iniConfig, setIniConfig] = useState<IniConfig | null>(null);
  const [fastPolling, setFastPolling] = useState(false);

  // appMode derivation: runtime role first, INI as fallback while health loads.
  const appMode: 'standalone' | 'server' | 'client' = syncHealth
    ? (syncHealth.role === 'server' ? 'server' : syncHealth.role === 'client' ? 'client' : 'standalone')
    : (iniConfig?.enabled ? (iniConfig.role === 'server' ? 'server' : 'client') : 'standalone');

  const iniMode: 'standalone' | 'server' | 'client' = iniConfig?.enabled
    ? (iniConfig.role === 'server' ? 'server' : 'client')
    : 'standalone';
  const restartPending = !!syncHealth && iniConfig !== null && iniMode !== appMode;

  useEffect(() => {
    setFastPolling(restartPending);
  }, [restartPending]);

  const fetchIniConfig = useCallback(async () => {
    try { setIniConfig(await getIniConfig()); } catch { /* ignore */ }
  }, []);

  useEffect(() => { fetchIniConfig(); }, [fetchIniConfig]);

  const refresh = useCallback(async () => {
    const [health, alarmsResp] = await Promise.allSettled([
      getSyncHealth(),
      fetch(`${API_BASE_URL}/api/t3_device/alarms/active`),
    ]);
    if (health.status === 'fulfilled') {
      setSyncHealth(health.value);
    }
    if (alarmsResp.status === 'fulfilled' && alarmsResp.value.ok) {
      const d = await alarmsResp.value.json();
      setAlarmCount(typeof d?.total === 'number' ? d.total : Array.isArray(d) ? d.length : 0);
    } else {
      setAlarmCount(null);
    }
  }, []);

  useEffect(() => {
    refresh();
    // Fast-poll right after a mode change so the attention chip updates quickly.
    const interval = fastPolling ? 3_000 : 60_000;
    const id = setInterval(refresh, interval);
    return () => clearInterval(id);
  }, [refresh, fastPolling]);

  const centerDbOk: boolean | null = syncHealth
    ? (syncHealth.centerDbEnabled ? syncHealth.centerDbConnected : null)
    : null;

  const attention = restartPending
    ? 'Mode change pending — restart required to apply'
    : centerDbOk === false
      ? 'Shared database disconnected'
      : syncHealth?.writesBlocked
        ? 'Database writes are blocked'
        : syncHealth?.samplingPaused
          ? 'Sampling is paused'
          : null;

  return {
    syncHealth,
    alarmCount,
    attention,
    writesBlocked: !!syncHealth?.writesBlocked,
    refresh,
  };
};
