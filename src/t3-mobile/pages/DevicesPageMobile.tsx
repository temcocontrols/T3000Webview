/**
 * Mobile Devices - the mock's devices.html, reached from the device chip in the
 * app bar and from More -> Devices.
 *
 * Search pill, All/Online/Offline chips, one `.device-card` per device (status
 * dot, name, ip + product, state pill) and the "Scan network" button. Tapping a
 * card makes it current and returns to the page the user came from, which is what
 * the mock's links back to home.html do.
 */

import React, { useMemo, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { useMobilePage } from '../layout/MobilePageContext';
import { MobileIcon } from '../components/MobileIcon/MobileIcon';
import { useDeviceTreeStore } from '@t3-react/features/devices/store/deviceTreeStore';
import type { DeviceInfo } from '@t3-react/shared/types/device';

type Scope = 'all' | 'online' | 'offline';

const SCOPES: Array<{ id: Scope; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'online', label: 'Online' },
  { id: 'offline', label: 'Offline' },
];

const isOnline = (device: DeviceInfo) => device.status === 'online';

const nameOf = (device: DeviceInfo) =>
  device.nameShowOnTree || device.productName || `Device ${device.serialNumber}`;

const metaOf = (device: DeviceInfo): string => {
  const name = nameOf(device);
  const detail = device.productName && device.productName !== name ? device.productName : isOnline(device) ? 'online' : 'offline';
  return [device.ipAddress, detail].filter(Boolean).join(' · ') ||
    (device.comPort !== undefined ? `COM ${device.comPort}` : 'no address');
};

export const DevicesPageMobile: React.FC = () => {
  const navigate = useNavigate();
  const devices = useDeviceTreeStore((s) => s.devices);
  const selectedDevice = useDeviceTreeStore((s) => s.selectedDevice);
  const selectDevice = useDeviceTreeStore((s) => s.selectDevice);
  const loadDevicesWithSync = useDeviceTreeStore((s) => s.loadDevicesWithSync);

  const [search, setSearch] = useState('');
  const [scope, setScope] = useState<Scope>('all');
  const [scanning, setScanning] = useState(false);
  const [scanResult, setScanResult] = useState('');

  const onlineCount = useMemo(() => devices.filter(isOnline).length, [devices]);

  useMobilePage({
    title: 'Devices',
    subtitle: `${onlineCount} online · ${devices.length - onlineCount} offline`,
    backTo: '/t3000',
  });

  const visible = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return devices.filter((device) => {
      if (scope === 'online' && !isOnline(device)) return false;
      if (scope === 'offline' && isOnline(device)) return false;
      if (!needle) return true;
      return (
        nameOf(device).toLowerCase().includes(needle) ||
        String(device.serialNumber).includes(needle) ||
        String(device.ipAddress ?? '').includes(needle)
      );
    });
  }, [devices, search, scope]);

  // `selectDevice` also kicks off a background point sync that can block for a
  // while on an offline panel, so it is not awaited: it has already set the
  // selection when it returns the promise, and the page can close right away.
  const handleSelect = (device: DeviceInfo) => {
    void selectDevice(device);
    // Reached from the chip or from More: go back where the user came from, but
    // a deep link straight to this page has no history to pop.
    navigate((window.history.state?.idx ?? 0) > 0 ? -1 : '/t3000');
  };

  const handleScan = async () => {
    setScanning(true);
    setScanResult('');
    try {
      await loadDevicesWithSync();
      const found = useDeviceTreeStore.getState().devices;
      const online = found.filter(isOnline).length;
      setScanResult(`Scan complete · ${found.length} devices found, ${online} online, ${found.length - online} offline`);
    } catch (caught) {
      setScanResult(caught instanceof Error ? caught.message : 'Scan failed');
    } finally {
      setScanning(false);
    }
  };

  return (
    <>
      <label className="search">
        <MobileIcon name="search" size={16} />
        <input
          type="search"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder="Search devices"
          aria-label="Search devices"
        />
      </label>

      <div className="chips">
        {SCOPES.map((item) => (
          <button
            key={item.id}
            type="button"
            className="chip"
            aria-pressed={scope === item.id}
            onClick={() => setScope(item.id)}
          >
            {item.label}
          </button>
        ))}
      </div>

      {visible.length === 0 ? (
        <div className="empty">
          <div>
            <b>{devices.length === 0 ? 'No devices yet' : 'Nothing matches this filter'}</b>
          </div>
          <div className="muted">
            {devices.length === 0 ? 'Scan the LAN to find T3 controllers.' : 'Try another search or scope.'}
          </div>
        </div>
      ) : (
        visible.map((device) => {
          const current = selectedDevice?.serialNumber === device.serialNumber;
          const online = isOnline(device);
          return (
            <button
              key={device.serialNumber}
              type="button"
              className={current ? 'device-card current' : 'device-card'}
              aria-current={current ? 'true' : undefined}
              onClick={() => handleSelect(device)}
            >
              <span className={online ? 'dot' : 'dot off'} />
              <span className="t">
                <b>{nameOf(device)}</b>
                <span>{metaOf(device)}</span>
              </span>
              <span className={current ? 'pill info' : online ? 'pill neutral' : 'pill bad'}>
                {current ? 'Selected' : online ? 'Online' : 'Offline'}
              </span>
            </button>
          );
        })
      )}

      <div className="btn-row stack" style={{ marginTop: 4 }}>
        <button
          type="button"
          className={scanning ? 'btn primary is-busy' : 'btn primary'}
          onClick={handleScan}
          disabled={scanning}
        >
          {scanning ? 'Scanning…' : 'Scan network'}
        </button>
      </div>

      {scanResult ? (
        <p className="muted" style={{ padding: '0 4px' }}>
          {scanResult}
        </p>
      ) : null}

      <div className="muted" style={{ padding: '0 4px' }}>
        Devices are discovered on the LAN — there is nothing to add by hand. Tap a device to make it
        current; the app bar shows it on every page.
      </div>
    </>
  );
};
