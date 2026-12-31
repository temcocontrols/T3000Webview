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
import {
  KIND_LABEL,
  bindingDiagnosticRows,
  channelInfoRows,
  deviceStateCounts,
  formatTime,
} from '../bindingSummary';
import { FaceplateHost } from './FaceplateHost';
import { faceplateAspectFor } from './DeviceFaceplate';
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

/** One label/value row in the channel info card. */
const InfoRow: React.FC<{ label: string; value: string; hint?: string }> = ({
  label,
  value,
  hint,
}) => (
  <div className={styles.channelRow}>
    <span className={styles.channelKey}>{label}</span>
    <span className={styles.channelVal} title={hint ?? value}>
      {value}
    </span>
  </div>
);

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
  const [selectedChannel, setSelectedChannel] = useState<string | null>(null);
  const dragRef = useRef<{ startX: number; startWidth: number } | null>(null);

  // Picking a channel is per-device: switch device → the info card resets.
  useEffect(() => {
    setSelectedChannel(null);
  }, [device?.serialNumber]);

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

  // The drawing's height follows the model's row count (a TSTAT11 plate is much
  // shorter than a T3-BB): wider panel → larger faceplate (page scrolls).
  // Panel chrome = 2 × 12 px padding + 2 px border.
  const faceplateHeight = Math.round(
    Math.max(120, plateWidth - PLATE_PADDING_X * 2 - 2) * faceplateAspectFor(model)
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
  // Exact reason the faceplate model is unresolved (shown in the plate's error bar).
  const fallbackReason = diag.isFallback
    ? diag.miniType != null
      ? `mini_type ${diag.miniType} (${diag.miniTypeName ?? '—'}) is not in the PRODUCT_* table`
      : diag.settingsTried && !diag.settingsOk
        ? `settings read failed: ${diag.settingsError ?? 'unknown error'}`
        : 'device settings not read'
    : null;
  const diagReadTitle = `last update: ${formatTime(diag.lastUpdated)}\n${online ? 'online' : 'offline'}${
    diag.loading ? ' · loading' : ''
  }${diag.syncing ? ' · reading from device' : ''}${diag.error ? `\nerror: ${diag.error}` : ''}`;

  const diagRows = bindingDiagnosticRows(binding, online, device?.serialNumber ?? null);
  const selected = selectedChannel ? (binding.states[selectedChannel] ?? null) : null;
  const { outputsOnList, alarmLampCount, inputsOnCount } = deviceStateCounts(binding);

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
              selectedChannel={selectedChannel}
              onSelectChannel={setSelectedChannel}
              noticeReason={fallbackReason}
              noticeDetail={diag.isFallback ? diag.detail : null}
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
                <span className={styles.diagHint}>hover a row · click a channel</span>
              </div>
              <div className={styles.diagBody}>
                {diagRows.map((row) => (
                  <div key={row.label} className={styles.diagRow} title={row.hint}>
                    <span className={styles.diagKey}>{row.label}</span>
                    <span className={styles.diagVal}>{row.value}</span>
                  </div>
                ))}
              </div>
            </div>

            {selected && (
              <div
                className={styles.channelCard}
                data-channel-info={selected.id}
                aria-label={`${selected.id} details`}
              >
                <div className={styles.channelCardHead}>
                  <span className={styles.channelTitle}>{selected.id}</span>
                  <span className={styles.channelKind}>{KIND_LABEL[selected.kind]}</span>
                  <button
                    type="button"
                    className={styles.channelClose}
                    onClick={() => setSelectedChannel(null)}
                    title="Close channel info"
                    aria-label="Close channel info"
                  >
                    ✕
                  </button>
                </div>
                <div className={styles.channelBody}>
                  {channelInfoRows(selected).map((row) => (
                    <InfoRow key={row.label} label={row.label} value={row.value} hint={row.hint} />
                  ))}
                </div>
              </div>
            )}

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
