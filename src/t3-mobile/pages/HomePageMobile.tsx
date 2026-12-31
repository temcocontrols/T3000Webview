/**
 * Mobile Home - laid out like the mock's home.html:
 * hero reading + four stats, a tags/snapshot card, the shortcut row, active
 * alarms and the device's own health. Values come from the live stores; a
 * section with no data is left out rather than filled with placeholder text.
 */

import React, { useMemo } from 'react';
import { Link } from 'react-router-dom';
import { getRangeLabel } from '@t3-shared/data/rangeTables';
import { useInputsPage } from '@t3-shared/features/inputs/hooks/useInputsPage';
import { useMobilePage } from '../layout/MobilePageContext';
import { MobileIcon, type MobileIconName } from '../components/MobileIcon/MobileIcon';
import { useDeviceTreeStore } from '@t3-react/features/devices/store/deviceTreeStore';
import { useAlarmStore } from '@t3-react/features/alarms/store/alarmStore';
import { formatValue, isManual, pointId, rangeCode, unitLabel } from '../features/points/pointKind';

interface Shortcut {
  to: string;
  label: string;
  icon: MobileIconName;
}

const SHORTCUTS: Shortcut[] = [
  { to: '/t3000/inputs', label: 'Inputs', icon: 'inputs' },
  { to: '/t3000/outputs', label: 'Outputs', icon: 'outputs' },
  { to: '/t3000/variables', label: 'Variables', icon: 'variables' },
  { to: '/t3000/alarms', label: 'Alarms', icon: 'alert' },
];

const timeOf = (value: Date | string | undefined): string => {
  if (!value) return '';
  const date = value instanceof Date ? value : new Date(value);
  return Number.isNaN(date.getTime()) ? '' : date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
};

export const HomePageMobile: React.FC = () => {
  const selectedDevice = useDeviceTreeStore((s) => s.selectedDevice);
  const devices = useDeviceTreeStore((s) => s.devices);
  const activeAlarms = useAlarmStore((s) => s.activeAlarms);
  const getUnacknowledgedCount = useAlarmStore((s) => s.getUnacknowledgedCount);
  const { inputs } = useInputsPage();

  const alarmCount = useMemo(
    () => (activeAlarms.length ? getUnacknowledgedCount() : 0),
    [activeAlarms, getUnacknowledgedCount],
  );

  useMobilePage({
    title: 'Home',
    subtitle: selectedDevice?.nameShowOnTree ?? 'No device selected',
    deviceChip: true,
  });

  const online = selectedDevice?.status === 'online';
  const onlineCount = devices.filter((device) => device.status === 'online').length;

  /* the hero shows the first temperature point, so it reads like the mock's 22.5 °C */
  const heroRow = useMemo(() => {
    const temperature = inputs.find((input) => /°\s?[CF]/i.test(unitLabel(input.units)));
    return temperature ?? inputs[0];
  }, [inputs]);

  const snapshot = useMemo(() => inputs.slice(0, 4), [inputs]);

  const heroValue = heroRow ? formatValue(heroRow.fValue) : '';
  const heroUnit = heroRow ? unitLabel(heroRow.units) : '';
  const heroLabel = heroRow
    ? `${heroRow.fullLabel || heroRow.label || pointId(String(heroRow.inputIndex ?? ''), 'input')} · ${getRangeLabel(
        'INPUT',
        rangeCode(heroRow),
        String(heroRow.digitalAnalog) === '1' ? 1 : 0,
      )}`
    : selectedDevice
      ? 'No point values loaded'
      : 'Pick a device to begin';

  return (
    <>
      <section className="hero hero-single">
        <div className="hero-row">
          <div className="hv">
            {heroRow ? (
              <span className="value">
                {heroValue}
                {heroUnit ? <small>{heroUnit}</small> : null}
              </span>
            ) : null}
            <span className="sub">{heroLabel}</span>
          </div>
          {heroRow ? (
            <span className="pill-on-brand">{isManual(heroRow) ? 'Manual' : 'Auto'}</span>
          ) : null}
        </div>

        <div className="hero-stats">
          <div>
            <b>{alarmCount}</b>
            <span>Alarms</span>
          </div>
          <div>
            <b>{inputs.length}</b>
            <span>Points</span>
          </div>
          <div>
            <b>
              {onlineCount}/{devices.length}
            </b>
            <span>Devices</span>
          </div>
          <div>
            <b>{selectedDevice ? (online ? 'OK' : 'Off') : '—'}</b>
            <span>Panel</span>
          </div>
        </div>
      </section>

      <section className="card">
        <div className="tags">
          <span className={online ? 'tag ok' : 'tag mute'}>{selectedDevice ? (online ? 'Online' : 'Offline') : 'No device'}</span>
          {heroRow ? <span className="tag">{isManual(heroRow) ? 'Manual' : 'Auto'}</span> : null}
          {heroRow ? (
            <span className="tag mute">{String(heroRow.digitalAnalog) === '1' ? 'Analog' : 'Digital'}</span>
          ) : null}
        </div>

        {snapshot.length > 0 ? (
          <div className="snap">
            {snapshot.map((input) => (
              <div key={String(input.inputIndex)}>
                <span className="k">{input.label || pointId(String(input.inputIndex ?? ''), 'input')}</span>
                <span className="v">
                  {formatValue(input.fValue)}
                  {unitLabel(input.units) ? ` ${unitLabel(input.units)}` : ''}
                </span>
              </div>
            ))}
          </div>
        ) : (
          <p className="muted" style={{ margin: '10px 0 0' }}>
            No point values yet — open Inputs to read them from the panel.
          </p>
        )}
      </section>

      <div className="section-head">
        <h2>Dashboard</h2>
        <Link to="/t3000/dashboard">Open</Link>
      </div>
      <Link className="row" to="/t3000/dashboard">
        <span className="lead">
          <MobileIcon name="layout" size={18} />
        </span>
        <span className="text">
          <b>
            {selectedDevice
              ? selectedDevice.nameShowOnTree || selectedDevice.productName || `SN-${selectedDevice.serialNumber}`
              : 'Device faceplate'}
          </b>
          <span>Faceplate, live state and channel readings</span>
        </span>
        <span className="chev">
          <MobileIcon name="chevron" size={16} />
        </span>
      </Link>

      <div className="section-head">
        <h2>Shortcuts</h2>
        <Link to="/t3000/more">All pages</Link>
      </div>
      <div className="card fn-card">
        <div className="fn-row">
          {SHORTCUTS.map((shortcut) => (
            <Link key={shortcut.to} className="fn" to={shortcut.to}>
              <MobileIcon name={shortcut.icon} size={24} />
              {shortcut.label}
            </Link>
          ))}
        </div>
      </div>

      <div className="section-head">
        <h2>Next up</h2>
        <Link to="/t3000/schedules">Schedules</Link>
      </div>
      <Link className="row" to="/t3000/schedules">
        <span className="lead">
          <MobileIcon name="calendar" size={18} />
        </span>
        <span className="text">
          <b>Weekly schedule</b>
          <span>Occupied periods on this panel</span>
        </span>
        <span className="reading">
          <b>Open</b>
          <span>Schedules</span>
        </span>
      </Link>

      <div className="section-head">
        <h2>Needs attention</h2>
        <Link to="/t3000/alarms">All alarms</Link>
      </div>
      {alarmCount > 0 ? (
        activeAlarms.slice(0, 2).map((alarm) => {
          const critical = String(alarm.priority).toLowerCase() === 'critical';
          return (
            <Link key={alarm.id} className={critical ? 'alarm' : 'alarm warn'} to="/t3000/alarms">
              <span className="ico">
                <MobileIcon name={critical ? 'alert' : 'bell'} size={18} />
              </span>
              <span className="t">
                <b>
                  {alarm.message || alarm.objectName}
                  <span className="sev">{String(alarm.priority)}</span>
                </b>
                <p>
                  {alarm.deviceName || selectedDevice?.nameShowOnTree || 'Device'} · {timeOf(alarm.timestamp)}
                </p>
              </span>
            </Link>
          );
        })
      ) : (
        <section className="card">
          <p className="muted" style={{ margin: 0 }}>
            No active alarms on this panel.
          </p>
        </section>
      )}

      <div className="section-head">
        <h2>Trending now</h2>
        <Link to="/t3000/trendlogs">Trendlogs</Link>
      </div>
      <Link className="card chart-card hoverable" to="/t3000/trends/chart">
        <div className="stat-row">
          {(snapshot.length ? snapshot.slice(0, 3) : [null, null, null]).map((input, position) => (
            <div key={input ? String(input.inputIndex) : `empty-${position}`}>
              <span className="k">
                {input ? input.label || pointId(String(input.inputIndex ?? ''), 'input') : 'No point'}
              </span>
              <span className="v">{input ? formatValue(input.fValue) : '—'}</span>
            </div>
          ))}
        </div>
        <div className="chart-legend">
          <span>Open the chart</span>
          <span>Trendlogs</span>
        </div>
      </Link>

      <div className="section-head">
        <h2>Device health</h2>
        <Link to="/t3000/network">Details</Link>
      </div>
      <section className="card">
        <div className="kv">
          <span className="k">Device</span>
          <span className="v">{selectedDevice?.nameShowOnTree ?? '—'}</span>
        </div>
        <div className="kv">
          <span className="k">Address</span>
          <span className="v">{selectedDevice?.ipAddress ?? '—'}</span>
        </div>
        <div className="kv">
          <span className="k">Serial</span>
          <span className="v">{selectedDevice?.serialNumber ?? '—'}</span>
        </div>
        <div className="kv">
          <span className="k">State</span>
          <span className="v">{selectedDevice ? (online ? 'Online' : 'Offline') : 'No device'}</span>
        </div>
      </section>

      {!selectedDevice ? (
        <div className="hint">Choose a device first — every page here reads and writes the selected panel.</div>
      ) : null}

      <div className="hint">
        The hero shows the first temperature point on the panel. Tap a row on Inputs, Outputs or Variables for
        the point page; range and units live there.
      </div>
    </>
  );
};
