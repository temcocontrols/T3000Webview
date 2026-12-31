/**
 * Mobile More - the mock's more.html, group for group:
 * Control / Monitoring / Points & data / Design / Tooling / System, each a
 * 2-column grid of `.mini` cards (icon tile + count pill, title, hint), then the
 * "wide screen" note and the app-info card. Counts are shown only where the app
 * actually knows them.
 *
 * Entries inside each group keep the desktop page order (Programs → PID loops →
 * Schedules → Holidays, Graphics → …), and the dock's own pages (Home, Inputs,
 * Outputs, Variables, Dashboard) are not repeated here.
 */

import React from 'react';
import { Link } from 'react-router-dom';
import { useMobilePage } from '../layout/MobilePageContext';
import { MobileIcon, type MobileIconName } from '../components/MobileIcon/MobileIcon';
import { useDeviceTreeStore } from '@t3-react/features/devices/store/deviceTreeStore';
import { useBrandText } from '@t3-react/shared/hooks/useBrandText';
import { useAlarmStore } from '@t3-react/features/alarms/store/alarmStore';

interface MoreEntry {
  to: string;
  label: string;
  hint: string;
  icon: MobileIconName;
  count?: string;
  bad?: boolean;
}

const buildGroups = (alarmCount: number, deviceCount: number): Array<{ title: string; entries: MoreEntry[] }> => [
  {
    title: 'Control',
    entries: [
      { to: '/t3000/programs', label: 'Programs', hint: 'PLC logic', icon: 'code' },
      { to: '/t3000/pidloops', label: 'PID loops', hint: 'Setpoint control', icon: 'sliders' },
      { to: '/t3000/schedules', label: 'Schedules', hint: 'Weekly time programs', icon: 'calendar' },
      { to: '/t3000/holidays', label: 'Holidays', hint: 'Calendar exceptions', icon: 'flag' },
    ],
  },
  {
    title: 'Monitoring',
    entries: [
      {
        to: '/t3000/alarms',
        label: 'Alarms',
        hint: 'Active and history',
        icon: 'bell',
        count: alarmCount ? String(alarmCount) : undefined,
        bad: alarmCount > 0,
      },
      { to: '/t3000/trendlogs', label: 'Trendlogs', hint: 'Recorded history', icon: 'list' },
      { to: '/t3000/trends/chart', label: 'Trend chart', hint: 'Plot a range', icon: 'chart' },
      { to: '/t3000/fdd', label: 'Fault detection', hint: 'Rules and findings', icon: 'alert' },
    ],
  },
  {
    title: 'Points & data',
    entries: [
      { to: '/t3000/tables', label: 'Tables', hint: 'Lookup data', icon: 'table' },
      { to: '/t3000/custom-units', label: 'Custom units', hint: 'Codes 34–38', icon: 'inputs' },
      { to: '/t3000/haystack-tags', label: 'Haystack tags', hint: 'Semantic model', icon: 'tag' },
      { to: '/t3000/auto-tagging', label: 'Auto-tagging', hint: 'MCP preview', icon: 'check' },
      { to: '/t3000/buildings', label: 'Buildings', hint: 'Site structure', icon: 'pin' },
    ],
  },
  {
    title: 'Design',
    entries: [
      { to: '/t3000/graphics', label: 'Graphics', hint: 'Floor plans', icon: 'image' },
      { to: '/t3000/hvac-designer', label: 'HVAC schematic', hint: 'Equipment layout', icon: 'gauge' },
      { to: '/t3000/design', label: 'Design hub', hint: 'Projects and deploy state', icon: 'frame', count: 'Entry' },
      { to: '/t3000/tstat10-simulator', label: 'Tstat10 simulator', hint: 'LCD preview', icon: 'screen' },
    ],
  },
  {
    title: 'Tooling',
    entries: [
      { to: '/t3000/ai-chat', label: 'AI assistant', hint: 'Chat over MCP', icon: 'spark' },
      { to: '/t3000/ai-assistant/mcp', label: 'MCP server', hint: 'Tool catalogue', icon: 'server' },
      { to: '/t3000/database/config', label: 'Database', hint: 'Trend database', icon: 'table' },
      { to: '/t3000/develop/logs', label: 'Logs', hint: 'T3000 logs', icon: 'list' },
    ],
  },
  {
    title: 'System',
    entries: [
      {
        to: '/t3000/devices',
        label: 'Devices',
        hint: 'Scan and switch',
        icon: 'chip',
        count: deviceCount ? String(deviceCount) : undefined,
      },
      { to: '/t3000/array', label: 'Array', hint: 'Point array view', icon: 'table' },
      { to: '/t3000/network', label: 'Device & network', hint: 'IP, time, memory', icon: 'network' },
      { to: '/t3000/settings', label: 'Settings', hint: 'Units, theme', icon: 'gear' },
      { to: '/t3000/users', label: 'Users', hint: 'Built-in account', icon: 'user', count: '1' },
    ],
  },
];

export const MorePageMobile: React.FC = () => {
  const brand = useBrandText();
  const devices = useDeviceTreeStore((s) => s.devices);
  const selectedDevice = useDeviceTreeStore((s) => s.selectedDevice);
  const activeAlarms = useAlarmStore((s) => s.activeAlarms);
  const getUnacknowledgedCount = useAlarmStore((s) => s.getUnacknowledgedCount);

  const alarmCount = activeAlarms.length ? getUnacknowledgedCount() : 0;
  const groups = buildGroups(alarmCount, devices.length);

  useMobilePage({
    title: 'More',
    subtitle: selectedDevice?.nameShowOnTree ? `All screens · ${selectedDevice.nameShowOnTree}` : 'All screens',
  });

  return (
    <>
      {groups.map((group) => (
        <React.Fragment key={group.title}>
          <div className="section-head">
            <h2>{group.title}</h2>
          </div>
          <div className="grid-cards">
            {group.entries.map((entry) => (
              <Link key={`${group.title}-${entry.to}`} className="mini" to={entry.to}>
                <span className="head">
                  <span className="mi plain">
                    <MobileIcon name={entry.icon} size={20} />
                  </span>
                  {entry.count ? (
                    <span className={entry.bad ? 'count bad' : 'count'}>{entry.count}</span>
                  ) : null}
                </span>
                <b>{entry.label}</b>
                <small>{entry.hint}</small>
              </Link>
            ))}
          </div>
        </React.Fragment>
      ))}

      <div className="nav-note">
        <span>
          Sync configuration, file browser, documentation and the tables editor stay on a{' '}
          <b>wide screen</b>.
        </span>
      </div>

      <div className="card" style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
        <span
          style={{
            width: 40,
            height: 40,
            borderRadius: 6,
            display: 'grid',
            placeItems: 'center',
            background: 'var(--brand)',
            color: '#fff',
            font: '600 13px/1 var(--font)',
          }}
        >
          T3
        </span>
        <span style={{ flex: 1, minWidth: 0 }}>
          <b style={{ display: 'block', font: '500 15px/20px var(--font)' }}>{brand('T3000 Web')}</b>
          <span className="muted">
            {devices.length} devices
            {selectedDevice?.nameShowOnTree ? ` · ${selectedDevice.nameShowOnTree}` : ''}
          </span>
        </span>
        <span className={selectedDevice ? 'pill ok' : 'pill neutral'}>{selectedDevice ? 'Selected' : 'No device'}</span>
      </div>
    </>
  );
};
