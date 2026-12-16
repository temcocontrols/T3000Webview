/**
 * DeviceHero — the Home hero: a virtual device (faceplate drawing) beside the
 * state panel for the device being viewed (issue #508).
 *
 * Everything on the drawing and in the state panel is live:
 *   - model / counts come from the device type (mini_type, settings Action 17)
 *   - lamps, rockers and tag labels come from the bound point rows
 *   - the rocker writes the digital output through the Outputs page write path
 */
import React, { useCallback } from 'react';
import { ArrowClockwiseRegular } from '@fluentui/react-icons';
import type { DeviceInfo } from '../../../shared/types/device';
import { deviceOptionLabel } from '../../../shared/utils/deviceTreeList';
import { useDeviceFaceplate } from '@t3-react/shared/hooks/useDeviceFaceplate';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import { useStatusBarStore } from '@t3-react/store/statusBarStore';
import { FaceplateHost } from './FaceplateHost';
import styles from './DeviceHero.module.css';

export interface DeviceHeroProps {
  device: DeviceInfo | null;
  online: boolean;
  devices: DeviceInfo[];
  alarmCount: number | null;
  /** Shared-database write guard — rockers become read-only while writes are blocked. */
  writesBlocked?: boolean;
  onSelectDevice: (device: DeviceInfo) => void;
  onRefresh: () => void;
}

const FACEPLATE_HEIGHT = 820;

const QUICK_LINKS = [
  { label: 'Inputs', hash: '#/t3000/inputs' },
  { label: 'Outputs', hash: '#/t3000/outputs' },
  { label: 'Variables', hash: '#/t3000/variables' },
  { label: 'Alarms', hash: '#/t3000/alarms' },
  { label: 'Trend Logs', hash: '#/t3000/trendlogs' },
  { label: 'Settings', hash: '#/t3000/settings' },
];

function formatTime(date: Date | null): string {
  if (!date) return '—';
  return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
}

export const DeviceHero: React.FC<DeviceHeroProps> = ({
  device,
  online,
  devices,
  alarmCount,
  writesBlocked = false,
  onSelectDevice,
  onRefresh,
}) => {
  const setMessage = useStatusBarStore((state) => state.setMessage);
  const binding = useDeviceFaceplate(device, { online, writesBlocked });
  const model = binding.model;

  const name = device
    ? (device.nameShowOnTree || device.productName || `SN-${device.serialNumber}`)
    : '';

  const handleRefresh = useCallback(() => {
    onRefresh();
    void binding.refresh({ fromDevice: true });
  }, [onRefresh, binding]);

  usePageRefresh(handleRefresh);

  const handleToggleChannel = useCallback(
    async (channelId: string) => {
      const state = binding.states[channelId];
      if (state && !state.writable) {
        setMessage(
          `${channelId} is read-only${state.readOnlyReason ? ` — ${state.readOnlyReason}` : ''}`,
          'warning'
        );
        return;
      }
      try {
        const nextOn = await binding.toggleOutput(channelId);
        const label = state?.fullLabel || state?.shortLabel || channelId;
        setMessage(`${channelId} ${label} → ${nextOn ? 'ON' : 'OFF'} (Manual)`, 'success');
      } catch (err) {
        setMessage(
          `Failed to write ${channelId}: ${err instanceof Error ? err.message : String(err)}`,
          'error'
        );
      }
    },
    [binding, setMessage]
  );

  const diag = binding.diagnostics;
  const diagType = diag.miniType != null
    ? `mini_type ${diag.miniType} (${diag.miniTypeName})${diag.fw ? ` · fw ${diag.fw}` : ''}${
        diag.maxIn != null || diag.maxOut != null
          ? ` · max_in ${diag.maxIn ?? 0} / max_out ${diag.maxOut ?? 0}`
          : ''
      }`
    : `settings ${diag.settingsTried ? 'failed' : 'not read'} · class ${
        diag.productClassLabel ?? '—'
      } · name "${diag.productName ?? '—'}"`;
  const diagModel = diag.isFallback
    ? `unresolved → default T3-BB · ${diag.inCount} UI / ${diag.doCount} DO / ${diag.aoCount} AO`
    : `${diag.modelLabel} · ${diag.inCount} UI / ${diag.doCount} DO / ${diag.aoCount} AO`;
  const diagPoints = `IN ${diag.inputRows} rows${diag.inputRange ? ` (${diag.inputRange})` : ''} · OUT ${
    diag.outputRows
  } rows${diag.outputRange ? ` (${diag.outputRange})` : ''} · matched ${diag.channelsMatched}/${
    diag.channelsTotal
  }`;
  const diagRead = `${online ? '' : 'offline · '}${formatTime(diag.lastUpdated)}${
    diag.syncing ? ' · reading…' : ''
  }${diag.loading ? ' · loading…' : ''}${diag.error ? ` · ${diag.error}` : ''}`;

  // Hover details: exactly what was read, what matched and why.
  const diagTypeTitle = [
    `device: SN ${device?.serialNumber ?? '—'} · productName "${diag.productName ?? '—'}"`,
    `productClassId: ${diag.productClassLabel ?? '—'}${diag.productClassNote ? ` (${diag.productClassNote})` : ''}`,
    `nameShowOnTree: "${diag.nameShowOnTree ?? '—'}" · showLabelName: "${diag.showLabelName ?? '—'}"`,
    `settings read: panel ${diag.settingsTarget.panelId ?? '—'} · object ${diag.settingsTarget.objectInstance ?? '—'} → ${
      diag.settingsOk
        ? 'ok (400 bytes)'
        : diag.settingsTried
          ? `error: ${diag.settingsError ?? 'unknown'}`
          : 'not attempted'
    }`,
    diag.settingsOk
      ? `mini_type ${diag.miniType} = ${diag.miniTypeName} · fw ${diag.fw} · max_in ${diag.maxIn ?? 0} · max_out ${diag.maxOut ?? 0}`
      : '',
  ]
    .filter(Boolean)
    .join('\n');
  const diagModelTitle = `rule: ${diag.rule}\n${diag.detail}\ncounts: ${diag.inCount} UI / ${diag.doCount} DO / ${diag.aoCount} AO${
    diag.isFallback ? '\n(default T3-BB layout — the device type was not resolved)' : ''
  }`;
  const diagWhyTitle = `${diag.detail}\nrule: ${diag.rule}${diag.isFallback ? ' (fallback counts)' : ''}`;
  const diagMapTitle = `UI n → input row n-1 · DO n → output row n-1 · AO n → output row doCount+n-1\n${diag.channelMapSummary}`;
  const diagPointsTitle = `input-points rows: ${diag.inputRows}${diag.inputRange ? ` (index ${diag.inputRange})` : ''}\noutput-points rows: ${diag.outputRows}${diag.outputRange ? ` (index ${diag.outputRange})` : ''}\nchannels with a point row: ${diag.channelsMatched}/${diag.channelsTotal}\n"—" = no reading / no point row`;
  const diagReadTitle = `last update: ${formatTime(diag.lastUpdated)}\n${online ? 'online' : 'offline'}${
    diag.loading ? ' · loading' : ''
  }${diag.syncing ? ' · reading from device' : ''}${diag.error ? `\nerror: ${diag.error}` : ''}`;

  const outputsSub =
    binding.outputsTotal != null ? `of ${binding.outputsTotal} digital outputs` : 'No output data';
  const lastUpdateSub = binding.error
    ? 'Last read failed'
    : !online
      ? 'Offline — last known values'
      : binding.syncing
        ? 'Reading from device…'
        : binding.loading
          ? 'Loading…'
          : 'Polls every 10 s';

  return (
    <div className={`${styles.section} ${styles.sectionFirst}`}>
      <div className={styles.header}>
        <h3 className={styles.title}>Virtual Device</h3>

        {devices.length > 0 && (
          <select
            className={styles.deviceSelect}
            value={device ? String(device.serialNumber) : ''}
            onChange={(e) => {
              const picked = devices.find((d) => String(d.serialNumber) === e.target.value);
              if (picked) onSelectDevice(picked);
            }}
            aria-label="Device shown on the virtual device"
          >
            {!device && <option value="">Select a device…</option>}
            {devices.map((d) => (
              <option key={d.serialNumber} value={String(d.serialNumber)}>
                {deviceOptionLabel(d)}
              </option>
            ))}
          </select>
        )}

        <span className={styles.headerSpacer} />

        {device && (
          <span className={`${styles.pill} ${online ? styles.pillOnline : styles.pillOffline}`}>
            {online ? 'Online' : 'Offline'}
          </span>
        )}
        <button className={styles.refreshBtn} onClick={handleRefresh} title="Refresh device state">
          <ArrowClockwiseRegular style={{ fontSize: 14 }} />
        </button>
        <button
          className={styles.systemLink}
          onClick={() => { window.location.hash = '#/t3000/trend-dashboard'; }}
          title="Open Trend Dashboard — trend logs, database storage, sync & activity"
        >
          Trend Dashboard →
        </button>
      </div>

      {device ? (
        <div className={styles.body}>
          <div className={styles.plateCol}>
            <FaceplateHost
              device={device}
              online={online}
              model={model}
              states={binding.states}
              height={FACEPLATE_HEIGHT}
              writingChannel={binding.writingChannel}
              portActivity={binding.portActivity}
              onToggleChannel={handleToggleChannel}
            />
          </div>

          <div className={styles.stateCol}>
            <div className={styles.deviceHead}>
              <div className={styles.deviceTitleRow}>
                <span className={styles.deviceName}>{name}</span>
                <span className={styles.modelChip}>{model.isFallback ? 'Unresolved' : model.label}</span>
              </div>
              <div className={styles.deviceMeta}>
                <span>SN {device.serialNumber}</span>
                {device.panelId != null && (
                  <>
                    <span className={styles.metaSep}>·</span>
                    <span>Panel {device.panelId}</span>
                  </>
                )}
                {device.protocol && (
                  <>
                    <span className={styles.metaSep}>·</span>
                    <span>{device.protocol}</span>
                  </>
                )}
                {device.ipAddress && (
                  <>
                    <span className={styles.metaSep}>·</span>
                    <span>{device.ipAddress}</span>
                  </>
                )}
              </div>
            </div>

            {binding.error && (
              <div className={styles.notice} role="status">
                {diag.inputRows + diag.outputRows === 0
                  ? 'Device read failed — no point rows cached in the database for this device yet.'
                  : 'Device read failed — showing the last values from the database.'}
              </div>
            )}

            <div className={styles.diag} aria-label="Binding diagnostics">
              <span className={styles.diagTitle}>Binding</span>
              <div className={styles.diagRow} title={diagTypeTitle}>
                <span className={styles.diagKey}>Type</span>
                <span className={styles.diagVal}>{diagType}</span>
              </div>
              <div className={styles.diagRow} title={diagModelTitle}>
                <span className={styles.diagKey}>Model</span>
                <span className={styles.diagVal}>{diagModel}</span>
              </div>
              <div className={styles.diagRow} title={diagMapTitle}>
                <span className={styles.diagKey}>Map</span>
                <span className={styles.diagVal}>{diag.channelMapSummary || '—'}</span>
              </div>
              <div className={styles.diagRow} title={diagPointsTitle}>
                <span className={styles.diagKey}>Points</span>
                <span className={styles.diagVal}>{diagPoints}</span>
              </div>
              <div className={styles.diagRow} title={diagWhyTitle}>
                <span className={styles.diagKey}>Why</span>
                <span className={styles.diagVal}>{diag.detail}</span>
              </div>
              <div className={styles.diagRow} title={diagReadTitle}>
                <span className={styles.diagKey}>Read</span>
                <span className={styles.diagVal}>{diagRead}</span>
              </div>
            </div>

            <div className={styles.stateGrid}>
              <div className={styles.tile}>
                <span className={styles.tileLabel}>Alarms</span>
                <span
                  className={`${styles.tileValue} ${
                    alarmCount == null ? '' : alarmCount > 0 ? styles.valueRed : styles.valueGreen
                  }`}
                >
                  {alarmCount ?? '—'}
                </span>
                <span className={styles.tileSub}>
                  {alarmCount == null
                    ? 'Unavailable'
                    : alarmCount === 0
                      ? 'All clear'
                      : 'Needs attention'}
                </span>
              </div>

              <div className={styles.tile}>
                <span className={styles.tileLabel}>Channels</span>
                <span className={styles.tileValue}>{`${model.inCount} UI`}</span>
                <span className={styles.tileSub}>
                  {model.isFallback
                    ? `default layout · ${model.doCount} DO · ${model.aoCount} AO`
                    : `${model.doCount} DO · ${model.aoCount} AO`}
                </span>
              </div>

              <div className={styles.tile}>
                <span className={styles.tileLabel}>Outputs ON</span>
                <span
                  className={`${styles.tileValue} ${
                    binding.outputsOn == null ? styles.valueMuted : ''
                  }`}
                >
                  {binding.outputsOn ?? '—'}
                </span>
                <span className={styles.tileSub}>{outputsSub}</span>
              </div>

              <div className={styles.tile}>
                <span className={styles.tileLabel}>Last update</span>
                <span
                  className={`${styles.tileValue} ${
                    binding.lastUpdated ? '' : styles.valueMuted
                  }`}
                >
                  {formatTime(binding.lastUpdated)}
                </span>
                <span className={styles.tileSub}>{lastUpdateSub}</span>
              </div>
            </div>

            <div className={styles.linksBlock}>
              <span className={styles.linksLabel}>Open</span>
              <div className={styles.links}>
                {QUICK_LINKS.map((link) => (
                  <button
                    key={link.label}
                    className={styles.linkBtn}
                    onClick={() => { window.location.hash = link.hash; }}
                  >
                    {link.label}
                  </button>
                ))}
              </div>
              <span className={styles.note}>
                Lamps show the live point state, tag columns show your channel labels. Click a DO
                rocker to switch the output (Manual).
              </span>
            </div>
          </div>
        </div>
      ) : (
        <div className={styles.empty}>
          No device found — add or discover a device to see its state here.
        </div>
      )}
    </div>
  );
};
