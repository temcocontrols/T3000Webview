/**
 * MobileShell - the phone layout for every route below `/t3000`.
 *
 *   app bar      back / title + subtitle / alarms / theme / more
 *   device chip  the selected device, one tap from any page
 *   content      the routed page (the only scroller)
 *   dock         Home / Inputs / Outputs / Variables / More
 *
 * Pages describe their app bar with useMobilePage(); the shell owns the chrome,
 * the theme and the device picker. The desktop layout never renders this.
 */

import React, { useEffect, useMemo } from 'react';
import { Outlet, useLocation, useNavigate } from 'react-router-dom';
import { MobileAppBar } from './MobileAppBar';
import { MobileDeviceChip } from './MobileDeviceChip';
import { MobileDock } from './MobileDock';
import { MobilePageProvider, useMobilePageMeta } from './MobilePageContext';
import { MobileThemeProvider, useMobileTheme } from '../theme/MobileTheme';
import { GlobalMessageBar } from '@t3-react/shared/components/GlobalMessageBar';
import { useUIStore } from '@t3-shared/store/uiStore';
import { useAlarmStore } from '@t3-react/features/alarms/store/alarmStore';
import { useDeviceTreeStore } from '@t3-react/features/devices/store/deviceTreeStore';
import { useBrandText } from '@t3-react/shared/hooks/useBrandText';
import '../styles/mobile.css';

/** Tab roots: reached from the dock, so they never show a back arrow. */
const TAB_ROOTS = ['/t3000', '/t3000/more', '/t3000/inputs', '/t3000/outputs', '/t3000/variables'];

const MobileShellInner: React.FC = () => {
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const meta = useMobilePageMeta();
  const brand = useBrandText();
  const { theme, toggleTheme } = useMobileTheme();

  const globalMessage = useUIStore((s) => s.globalMessage);
  const dismissGlobalMessage = useUIStore((s) => s.dismissGlobalMessage);

  const activeAlarms = useAlarmStore((s) => s.activeAlarms);
  const getUnacknowledgedCount = useAlarmStore((s) => s.getUnacknowledgedCount);
  const alarmCount = useMemo(
    () => (activeAlarms.length ? getUnacknowledgedCount() : 0),
    [activeAlarms, getUnacknowledgedCount],
  );

  const selectedDevice = useDeviceTreeStore((s) => s.selectedDevice);
  const fetchDevices = useDeviceTreeStore((s) => s.fetchDevices);
  const loadDevicesWithSync = useDeviceTreeStore((s) => s.loadDevicesWithSync);

  // Load devices once per session so the chip and every list have something to show.
  useEffect(() => {
    const init = async () => {
      await fetchDevices();
      if (useDeviceTreeStore.getState().devices.length === 0) {
        await loadDevicesWithSync();
      }
    };
    init();
  }, [fetchDevices, loadDevicesWithSync]);

  useEffect(() => {
    document.title = meta.title ? `${brand(meta.title)} - ${brand('T3000')}` : brand('T3000');
  }, [meta.title, brand]);

  const showBack = !TAB_ROOTS.includes(pathname.replace(/\/+$/, '') || '/');
  const handleBack = () => {
    if (meta.backTo) navigate(meta.backTo);
    else navigate(-1);
  };

  const deviceName = selectedDevice
    ? selectedDevice.nameShowOnTree || `Device ${selectedDevice.serialNumber}`
    : 'No device selected';
  const deviceMeta = selectedDevice
    ? [selectedDevice.ipAddress, selectedDevice.status === 'online' ? 'online' : 'offline']
        .filter(Boolean)
        .join(' - ')
    : 'Tap to pick a device';

  return (
    <div className="t3m shell" data-theme={theme}>
      <GlobalMessageBar message={globalMessage} onDismiss={dismissGlobalMessage} />

      <MobileAppBar
        title={meta.title ? brand(meta.title) : meta.title}
        subtitle={meta.subtitle ? brand(meta.subtitle) : meta.subtitle}
        chip={
          meta.deviceChip ? (
            <MobileDeviceChip
              name={deviceName}
              meta={deviceMeta}
              online={selectedDevice?.status === 'online'}
              onOpen={() => navigate('/t3000/devices')}
              flat
            />
          ) : undefined
        }
        showBack={showBack}
        onBack={handleBack}
        onRefresh={meta.onRefresh}
        alarmCount={alarmCount}
        theme={theme}
        onToggleTheme={toggleTheme}
        onOpenAlarms={() => navigate('/t3000/alarms')}
        onOpenMore={() => navigate('/t3000/more')}
      />

      <main className="content">
        <Outlet />
      </main>

      <MobileDock alarmCount={alarmCount} />
    </div>
  );
};

export const MobileShell: React.FC = () => (
  <MobileThemeProvider>
    <MobilePageProvider>
      <MobileShellInner />
    </MobilePageProvider>
  </MobileThemeProvider>
);
