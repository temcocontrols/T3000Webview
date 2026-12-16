/**
 * DeviceHero — the Home hero: a virtual device (faceplate drawing) beside the
 * state panel for the device being viewed (issue #508).
 *
 * Everything on the drawing and in the state panel is live:
 *   - model / counts come from the device type (mini_type, settings Action 17)
 *   - lamps, rockers and tag labels come from the bound point rows
 *   - the rocker writes the digital output through the Outputs page write path
 */
import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowClockwiseRegular, ArrowSwapRegular } from '@fluentui/react-icons';
import type { DeviceInfo } from '../../../shared/types/device';
import { deviceOptionLabel } from '../../../shared/utils/deviceTreeList';
import { useDeviceFaceplate } from '@t3-react/shared/hooks/useDeviceFaceplate';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import { useStatusBarStore } from '@t3-react/store/statusBarStore';
import { FaceplateHost } from './FaceplateHost';
import { FACEPLATE_ASPECT } from './DeviceFaceplate';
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

// Faceplate panel width — the drawing scales from it (height = inner width × aspect).
const PLATE_MIN_WIDTH = 360;
const PLATE_MAX_WIDTH = 1200;
const PLATE_DEFAULT_WIDTH = 520;
const PLATE_PADDING_X = 12;
const PLATE_WIDTH_STORAGE_KEY = 't3.faceplate.panelWidth';

function clampPlateWidth(value: number): number {
  return Math.min(PLATE_MAX_WIDTH, Math.max(PLATE_MIN_WIDTH, Math.round(value)));
}

function readStoredPlateWidth(): number {
  try {
    const stored = window.localStorage.getItem(PLATE_WIDTH_STORAGE_KEY);
    const parsed = stored ? parseInt(stored, 10) : NaN;
    if (Number.isFinite(parsed)) return clampPlateWidth(parsed);
  } catch {
    /* ignore storage errors */
  }
  return PLATE_DEFAULT_WIDTH;
}

function formatTime(date: Date | null): string {
  if (!date) return '—';
  return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
}

/** Small device switcher: icon button beside the device name (or a label button when empty). */
const DevicePicker: React.FC<{
  devices: DeviceInfo[];
  current: DeviceInfo | null;
  onSelect: (device: DeviceInfo) => void;
  label?: string;
}> = ({ devices, current, onSelect, label }) => {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    setOpen(false);
  }, [current?.serialNumber]);

  if (devices.length === 0) return null;

  return (
    <span className={styles.devicePicker}>
      <button
        type="button"
        className={label ? styles.devicePickerLabelBtn : styles.devicePickerIconBtn}
        onClick={() => setOpen((value) => !value)}
        title={label ?? 'Switch device'}
        aria-haspopup="listbox"
        aria-expanded={open}
      >
        {label ?? <ArrowSwapRegular style={{ fontSize: 13 }} />}
      </button>
      {open && (
        <>
          <span className={styles.devicePickerBackdrop} onClick={() => setOpen(false)} />
          <span className={styles.devicePickerMenu} role="listbox" aria-label="Devices">
            {devices.map((d) => {
              const active = current != null && d.serialNumber === current.serialNumber;
              return (
                <button
                  key={d.serialNumber}
                  type="button"
                  role="option"
                  aria-selected={active}
                  className={`${styles.devicePickerItem} ${
                    active ? styles.devicePickerItemActive : ''
                  }`}
                  onClick={() => {
                    onSelect(d);
                    setOpen(false);
                  }}
                >
                  {deviceOptionLabel(d)}
                </button>
              );
            })}
          </span>
        </>
      )}
    </span>
  );
};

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

  const [plateWidth, setPlateWidth] = useState<number>(() => readStoredPlateWidth());
  const dragRef = useRef<{ startX: number; startWidth: number } | null>(null);

  useEffect(() => {
    try {
      window.localStorage.setItem(PLATE_WIDTH_STORAGE_KEY, String(plateWidth));
    } catch {
      /* ignore storage errors */
    }
  }, [plateWidth]);

  const handleResizeStart = useCallback(
    (event: React.MouseEvent<HTMLDivElement>) => {
      event.preventDefault();
      dragRef.current = { startX: event.clientX, startWidth: plateWidth };
      const onMove = (moveEvent: MouseEvent) => {
        const drag = dragRef.current;
        if (!drag) return;
        setPlateWidth(clampPlateWidth(drag.startWidth + (moveEvent.clientX - drag.startX)));
      };
      const onUp = () => {
        dragRef.current = null;
        document.removeEventListener('mousemove', onMove);
        document.removeEventListener('mouseup', onUp);
        document.body.style.cursor = '';
        document.body.style.userSelect = '';
      };
      document.body.style.cursor = 'col-resize';
      document.body.style.userSelect = 'none';
      document.addEventListener('mousemove', onMove);
      document.addEventListener('mouseup', onUp);
    },
    [plateWidth]
  );

  const handleResizeKeyDown = useCallback((event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      setPlateWidth((width) => clampPlateWidth(width - 24));
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      setPlateWidth((width) => clampPlateWidth(width + 24));
    }
  }, []);

  // The drawing keeps the 1040 × 1900 ratio: wider panel → larger faceplate (page scrolls).
  // Panel chrome = 2 × 12 px padding + 2 px border.
  const faceplateHeight = Math.round(
    Math.max(120, plateWidth - PLATE_PADDING_X * 2 - 2) * FACEPLATE_ASPECT
  );

  const name = device
    ? (device.nameShowOnTree || device.productName || `SN-${device.serialNumber}`)
    : '';

  const handleRefresh = useCallback(() => {
    onRefresh();
    void binding.refresh({ fromDevice: true });
  }, [onRefresh, binding]);

  usePageRefresh(handleRefresh);

  // Surface a device/type read failure in the status bar (once per distinct message,
  // not on every poll) so it is visible even when the right panel is scrolled away.
  useEffect(() => {
    if (binding.error) setMessage(binding.error, 'error');
  }, [binding.error, setMessage]);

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

  const stateList = Object.values(binding.states);
  const outputsOnList = stateList.filter((state) => state.kind === 'DO' && state.on);
  const alarmLampCount = stateList.filter((state) => state.alarm).length;
  const inputsOnCount = stateList.filter((state) => state.kind === 'UI' && state.on).length;

  return (
    <div className={`${styles.section} ${styles.sectionFirst}`}>
      {device ? (
        <div className={styles.body}>
          <div className={styles.plateCol} style={{ width: plateWidth }}>
            <FaceplateHost
              device={device}
              online={online}
              model={model}
              states={binding.states}
              height={faceplateHeight}
              writingChannel={binding.writingChannel}
              portActivity={binding.portActivity}
              onToggleChannel={handleToggleChannel}
            />
          </div>

          <div
            className={styles.resizer}
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize the faceplate panel"
            aria-valuemin={PLATE_MIN_WIDTH}
            aria-valuemax={PLATE_MAX_WIDTH}
            aria-valuenow={plateWidth}
            tabIndex={0}
            title="Drag to resize the faceplate"
            onMouseDown={handleResizeStart}
            onKeyDown={handleResizeKeyDown}
          />

          <div className={styles.stateCol}>
            <div className={styles.deviceHead}>
              <div className={styles.deviceTitleRow}>
                <span className={styles.deviceName}>{name}</span>
                <span className={styles.modelChip}>{model.isFallback ? 'Unresolved' : model.label}</span>
                <DevicePicker devices={devices} current={device} onSelect={onSelectDevice} />
                <button
                  type="button"
                  className={styles.refreshBtn}
                  onClick={handleRefresh}
                  disabled={binding.syncing || binding.loading}
                  title="Refresh — re-read device type, points and port activity from the device"
                >
                  <ArrowClockwiseRegular
                    className={
                      binding.syncing || binding.loading ? styles.refreshSpin : undefined
                    }
                    style={{ fontSize: 13 }}
                  />
                </button>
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

            <div className={styles.stateCard} title="Device state — matches the lamps on the faceplate">
              <div className={styles.stateCardHead}>
                <span className={styles.stateCardTitle}>Device state</span>
                <span
                  className={`${styles.stateDot} ${
                    online ? styles.stateDotOnline : styles.stateDotOffline
                  }`}
                />
                <span className={styles.stateOnlineLabel}>{online ? 'Online' : 'Offline'}</span>
                <span className={styles.stateUpdated} title={diagReadTitle}>
                  {formatTime(binding.lastUpdated)}
                </span>
              </div>

              <div className={styles.stateBody}>
              <div className={styles.stateRow}>
                <span className={styles.stateKey}>Alarms</span>
                <span
                  className={`${styles.stateValue} ${
                    alarmCount == null ? '' : alarmCount > 0 ? styles.valueRed : styles.valueGreen
                  }`}
                >
                  {alarmCount ?? '—'}
                </span>
                <span
                  className={styles.stateSub}
                  title="Active alarms across all panels (GET /alarms/active)"
                >
                  {alarmCount == null
                    ? 'unavailable · all panels'
                    : `${alarmCount === 0 ? 'all clear' : 'needs attention'} · all panels`}
                </span>
                {binding.channels.length > 0 && (
                  <span className={styles.stateSub}>
                    {`· ${alarmLampCount} alarm lamp${alarmLampCount === 1 ? '' : 's'} (this device)`}
                  </span>
                )}
              </div>

              <div className={styles.stateRow}>
                <span className={styles.stateKey}>Outputs ON</span>
                <span className={styles.stateValue}>
                  {binding.outputsOn == null
                    ? '—'
                    : `${binding.outputsOn}${
                        binding.outputsTotal != null ? ` / ${binding.outputsTotal}` : ''
                      }`}
                </span>
                {outputsOnList.length > 0 ? (
                  <span className={styles.onChips}>
                    {outputsOnList.slice(0, 6).map((state) => (
                      <span
                        key={state.id}
                        className={styles.onChip}
                        title={state.fullLabel || state.shortLabel || state.id}
                      >
                        {state.label !== state.id ? `${state.id} ${state.label}` : state.id}
                      </span>
                    ))}
                    {outputsOnList.length > 6 && (
                      <span className={styles.onChipMore}>{`+${outputsOnList.length - 6}`}</span>
                    )}
                  </span>
                ) : (
                  <span className={styles.stateSub}>
                    {binding.outputsTotal != null ? 'all off' : 'no output data'}
                  </span>
                )}
              </div>

              <div className={styles.stateRow}>
                <span className={styles.stateKey}>Inputs</span>
                <span className={styles.stateValue}>{`${inputsOnCount} / ${model.inCount}`}</span>
                <span className={styles.stateSub}>lamps lit — digital ON, analog OK</span>
              </div>

              <div className={styles.stateRow}>
                <span className={styles.stateKey}>Channels</span>
                <span className={styles.stateValue}>
                  {`${model.inCount} UI · ${model.doCount} DO · ${model.aoCount} AO`}
                </span>
                <span className={styles.stateSub}>
                  {model.isFallback ? 'default T3-BB layout' : model.label}
                </span>
              </div>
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
              <div className={styles.diagHead}>
                <span className={styles.diagTitle}>Binding</span>
                <span className={styles.diagHint}>hover a row for details</span>
              </div>
              <div className={styles.diagBody}>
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
            </div>

          </div>
        </div>
      ) : (
        <div className={styles.emptyWrap}>
          <div className={styles.empty}>
            <div>No device found — add or discover a device to see its state here.</div>
            {devices.length > 0 && (
              <DevicePicker
                devices={devices}
                current={null}
                onSelect={onSelectDevice}
                label="Select device"
              />
            )}
          </div>
        </div>
      )}
    </div>
  );
};
