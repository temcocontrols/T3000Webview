/**
 * Dashboard Page (Home — device-first)
 *
 * Home shows the virtual device (faceplate) for the device selected in the
 * device tree. Everything related to trend logging / storage / sync /
 * monitoring lives on the Trend Dashboard sub-home (`/t3000/trend-dashboard`).
 */
import React, { useCallback, useEffect, useState } from 'react';
import { ChevronRightRegular, WarningRegular } from '@fluentui/react-icons';
import { useDeviceTreeStore } from '../../devices/store/deviceTreeStore';
import { getSyncHealth, SyncHealthData } from '../services/syncHealthApi';
import { API_BASE_URL } from '../../../config/constants';
import { getIniConfig, IniConfig } from '../../database/services/databaseConfigApi';
import { DeviceHero } from '../components/DeviceHero';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import styles from './DashboardPage.module.css';

export const DashboardPage: React.FC = () => {
  const { devices, deviceStatuses, selectedDevice, selectDevice } = useDeviceTreeStore();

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

  const fetchHealth = useCallback(async () => {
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
    fetchHealth();
    // Fast-poll right after a mode change so the attention chip updates quickly.
    const interval = fastPolling ? 3_000 : 60_000;
    const id = setInterval(fetchHealth, interval);
    return () => clearInterval(id);
  }, [fetchHealth, fastPolling]);

  usePageRefresh(fetchHealth);

  // Faceplate follows the selected device; falls back to the first online device, then the first device.
  const faceplateDevice = selectedDevice
    ?? devices.find((d) => deviceStatuses.get(d.serialNumber) === 'online')
    ?? devices[0]
    ?? null;
  const faceplateStatus = faceplateDevice ? deviceStatuses.get(faceplateDevice.serialNumber) : undefined;
  const faceplateOnline = faceplateStatus ? faceplateStatus === 'online' : faceplateDevice?.isOnline === true;

  const centerDbOk: boolean | null = syncHealth
    ? (syncHealth.centerDbEnabled ? syncHealth.centerDbConnected : null)
    : null;

  // Attention chip — Home only surfaces system problems; details live on the Trend Dashboard.
  const attention = restartPending
    ? 'Mode change pending — restart required to apply'
    : centerDbOk === false
      ? 'Shared database disconnected'
      : syncHealth?.writesBlocked
        ? 'Database writes are blocked'
        : syncHealth?.samplingPaused
          ? 'Sampling is paused'
          : null;

  return (
    <div className={styles.container}>
      <div className={styles.scrollArea}>

        {/* ── Attention chip (only when needed) ── */}
        {attention && (
          <div className={styles.attention} role="status">
            <WarningRegular className={styles.attentionIcon} />
            <span className={styles.attentionText}>{attention}</span>
            <button
              className={styles.attentionLink}
              onClick={() => { window.location.hash = '#/t3000/trend-dashboard'; }}
            >
              Trend Dashboard <ChevronRightRegular style={{ fontSize: 12 }} />
            </button>
          </div>
        )}

        {/* ── Virtual Device hero ── */}
        <DeviceHero
          device={faceplateDevice}
          online={faceplateOnline}
          devices={devices}
          alarmCount={alarmCount}
          writesBlocked={!!syncHealth?.writesBlocked}
          onSelectDevice={selectDevice}
          onRefresh={fetchHealth}
        />

      </div>
    </div>
  );
};
