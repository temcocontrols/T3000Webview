/**
 * Mobile Alarms - the mock's alarms.html: scope chips, an "Active" section of
 * `.alarm` cards (severity tile, title + severity badge, condition line, state
 * pill) and a "History" section of plain `.row`s.
 *
 * Acknowledging is not offered: no acknowledge endpoint exists in the app yet
 * (the desktop page collects the flag locally and its save is still a TODO), so
 * the card shows the state instead of a button that would do nothing.
 */

import React, { useMemo, useState } from 'react';
import { useMobilePage } from '../../../layout/MobilePageContext';
import { MobileIcon } from '../../../components/MobileIcon/MobileIcon';
import { useAlarmsPage } from '@t3-shared/features/alarms/hooks/useAlarmsPage';
import type { Alarm } from '@t3-shared/features/alarms/types/alarm.types';

type Scope = 'active' | 'history' | 'all';

const SCOPES: Array<{ id: Scope; label: string }> = [
  { id: 'active', label: 'Active' },
  { id: 'history', label: 'History' },
  { id: 'all', label: 'All' },
];

const matches = (value: string | undefined, pattern: RegExp): boolean =>
  pattern.test(
    String(value ?? '')
      .trim()
      .toLowerCase(),
  );

const isAcknowledged = (alarm: Alarm) => matches(alarm.acknowledged, /^(1|yes|true|acknowledged)$/);

const isResolved = (alarm: Alarm) => matches(alarm.status, /^(1|yes|true|resolved|cleared|normal)$/);

type Severity = 'critical' | 'warning' | 'info';

const severityOf = (alarm: Alarm): Severity => {
  const raw = String(alarm.priority ?? alarm.alarm_state ?? '')
    .trim()
    .toLowerCase();
  if (!raw) return 'info';
  if (/crit|fault|^[1-4]$/.test(raw)) return 'critical';
  if (/warn|high|^[5-8]$/.test(raw)) return 'warning';
  return 'info';
};

const titleOf = (alarm: Alarm) => alarm.message || alarm.description || `Alarm ${alarm.alarm_id}`;

const detailOf = (alarm: Alarm): string => {
  const condition = [alarm.description, alarm.alarm_type, alarm.source]
    .map((part) => String(part ?? '').trim())
    .filter((part) => part && part !== titleOf(alarm))
    .join(' · ');
  return [condition, String(alarm.time_stamp ?? '').trim(), alarm.panel ? `panel ${alarm.panel}` : '']
    .filter(Boolean)
    .join(' · ');
};

export const AlarmsPageMobile: React.FC = () => {
  const [scope, setScope] = useState<Scope>('active');
  const { alarms, loading, error, refreshing, selectedDevice, handleRefresh, handleRefreshFromDevice } =
    useAlarmsPage();

  const active = useMemo(() => alarms.filter((alarm) => !isResolved(alarm)), [alarms]);
  const history = useMemo(() => alarms.filter((alarm) => isResolved(alarm)), [alarms]);
  const unacknowledged = useMemo(() => active.filter((alarm) => !isAcknowledged(alarm)), [active]);

  useMobilePage({
    title: 'Alarms',
    subtitle: selectedDevice
      ? `${active.length} active · ${unacknowledged.length} unacknowledged`
      : 'No device selected',
    onRefresh: error && alarms.length === 0 ? handleRefresh : handleRefreshFromDevice,
  });

  const showActive = scope === 'active' || scope === 'all';
  const showHistory = scope === 'history' || scope === 'all';

  if (!selectedDevice) {
    return (
      <div className="empty">
        <div>
          <b>No device selected</b>
        </div>
        <div className="muted">Pick a device to see its alarms.</div>
      </div>
    );
  }

  if (loading && alarms.length === 0) {
    return (
      <div className="empty">
        <div className="muted">Loading alarms...</div>
      </div>
    );
  }

  if (error && alarms.length === 0) {
    return (
      <div className="empty">
        <div>
          <b>Could not load alarms</b>
        </div>
        <div className="muted">{error}</div>
        <button type="button" className="btn primary" onClick={handleRefresh}>
          Try again
        </button>
      </div>
    );
  }

  return (
    <>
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

      {showActive ? (
        <>
          <div className="section-head">
            <h2>Active</h2>
            <button type="button" className="link" onClick={handleRefreshFromDevice} disabled={refreshing}>
              {refreshing ? 'Refreshing...' : 'Refresh'}
            </button>
          </div>

          {active.length === 0 ? (
            <section className="card">
              <p className="muted" style={{ margin: 0 }}>
                No active alarms on this panel.
              </p>
            </section>
          ) : (
            active.map((alarm) => {
              const severity = severityOf(alarm);
              const acknowledged = isAcknowledged(alarm);
              return (
                <div key={alarm.alarm_id} className={severity === 'warning' ? 'alarm warn' : 'alarm'}>
                  <span className="ico">
                    <MobileIcon name={severity === 'critical' ? 'alert' : 'bell'} size={17} />
                  </span>
                  <span className="t">
                    <b>
                      {titleOf(alarm)}
                      {alarm.priority ? <span className="sev">{alarm.priority}</span> : null}
                    </b>
                    <p>{detailOf(alarm) || 'No further detail reported'}</p>
                  </span>
                  <span className={acknowledged ? 'pill ok' : 'pill info'} style={{ alignSelf: 'center' }}>
                    {acknowledged ? 'Ack' : 'Unack'}
                  </span>
                </div>
              );
            })
          )}
        </>
      ) : null}

      {showHistory ? (
        <>
          <div className="section-head">
            <h2>History</h2>
          </div>

          {history.length === 0 ? (
            <section className="card">
              <p className="muted" style={{ margin: 0 }}>
                Nothing resolved yet.
              </p>
            </section>
          ) : (
            <div className="list">
              {history.map((alarm) => (
                <div key={alarm.alarm_id} className="row">
                  <span className="lead plain">
                    <MobileIcon name={severityOf(alarm) === 'critical' ? 'alert' : 'check'} size={20} />
                  </span>
                  <span className="text">
                    <b>{titleOf(alarm)}</b>
                    <span>{detailOf(alarm)}</span>
                  </span>
                </div>
              ))}
            </div>
          )}
        </>
      ) : null}
    </>
  );
};
