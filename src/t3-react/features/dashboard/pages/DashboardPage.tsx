/**
 * Dashboard Page (Home — device-first)
 *
 * Home shows the virtual device (faceplate) for the device selected in the
 * device tree. Everything related to trend logging / storage / sync /
 * monitoring lives on the Trend Dashboard sub-home (`/t3000/trend-dashboard`).
 */
import React from 'react';
import { ChevronRightRegular, WarningRegular } from '@fluentui/react-icons';
import { useDeviceTreeStore } from '../../devices/store/deviceTreeStore';
import { DeviceHero } from '../components/DeviceHero';
import { useDashboardHealth } from '../hooks/useDashboardHealth';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import styles from './DashboardPage.module.css';

export const DashboardPage: React.FC = () => {
  const { devices, deviceStatuses, selectedDevice, selectDevice } = useDeviceTreeStore();
  const { alarmCount, attention, writesBlocked, refresh } = useDashboardHealth();

  usePageRefresh(refresh);

  // Faceplate follows the selected device; falls back to the first online device, then the first device.
  const faceplateDevice = selectedDevice
    ?? devices.find((d) => deviceStatuses.get(d.serialNumber) === 'online')
    ?? devices[0]
    ?? null;
  const faceplateStatus = faceplateDevice ? deviceStatuses.get(faceplateDevice.serialNumber) : undefined;
  const faceplateOnline = faceplateStatus ? faceplateStatus === 'online' : faceplateDevice?.isOnline === true;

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
          writesBlocked={writesBlocked}
          onSelectDevice={selectDevice}
          onRefresh={refresh}
        />

      </div>
    </div>
  );
};
