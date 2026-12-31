/**
 * Mobile Dashboard — the phone rendering of `/t3000/dashboard`.
 *
 * The desktop dashboard draws the faceplate beside its state panel; there is no
 * room for two columns on a phone, so the same live pieces are stacked: the
 * device head, the faceplate scaled to the screen width (taps still select and
 * toggle channels), then the Device state rows, the Binding diagnostics and the
 * selected channel's details.
 */
import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowClockwiseRegular } from '@fluentui/react-icons';
import { useDeviceTreeStore } from '@t3-react/features/devices/store/deviceTreeStore';
import { useDashboardHealth } from '@t3-react/features/dashboard/hooks/useDashboardHealth';
import { useDeviceFaceplate } from '@t3-react/shared/hooks/useDeviceFaceplate';
import {
  KIND_LABEL,
  bindingDiagnosticRows,
  channelInfoRows,
  deviceStateCounts,
  formatTime,
} from '@t3-react/features/dashboard/bindingSummary';
import { FaceplateHost } from '@t3-react/features/dashboard/components/FaceplateHost';
import { faceplateAspectFor } from '@t3-react/features/dashboard/components/DeviceFaceplate';
import { useStatusBarStore } from '@t3-react/store/statusBarStore';
import { useMobilePage } from '../../../layout/MobilePageContext';

/** The faceplate runs edge to edge, so it escapes the page's side padding. */
const PLATE_BLEED = -14;

/** A diagnostic / channel row: the caption above the value, which can be long. */
const InfoLine: React.FC<{ label: string; value: string; title?: string }> = ({
  label,
  value,
  title,
}) => (
  <div className="kv" style={{ flexDirection: 'column', alignItems: 'flex-start', gap: 2 }} title={title}>
    <span className="k">{label}</span>
    <span className="v" style={{ textAlign: 'left', overflowWrap: 'anywhere' }}>
      {value}
    </span>
  </div>
);

export const DashboardPageMobile: React.FC = () => {
  const { devices, deviceStatuses, selectedDevice } = useDeviceTreeStore();
  const setMessage = useStatusBarStore((s) => s.setMessage);
  const { alarmCount, attention, writesBlocked, refresh } = useDashboardHealth();

  // Faceplate follows the selected device; falls back to the first online device, then the first device.
  const device = selectedDevice
    ?? devices.find((d) => deviceStatuses.get(d.serialNumber) === 'online')
    ?? devices[0]
    ?? null;
  const status = device ? deviceStatuses.get(device.serialNumber) : undefined;
  const online = status ? status === 'online' : device?.isOnline === true;

  const binding = useDeviceFaceplate(device, { online, writesBlocked });
  const [selectedChannel, setSelectedChannel] = useState<string | null>(null);

  useMobilePage({
    title: 'Dashboard',
    subtitle: device ? (device.nameShowOnTree || device.productName || `SN-${device.serialNumber}`) : 'No device selected',
    backTo: '/t3000',
  });

  // The drawing is sized from the width it is given, so the phone always shows
  // the whole panel instead of a horizontally scrolling faceplate.
  const plateRef = useRef<HTMLDivElement | null>(null);
  const [plateWidth, setPlateWidth] = useState(0);

  useEffect(() => {
    const el = plateRef.current;
    if (!el) return;
    const measure = () => setPlateWidth(Math.round(el.clientWidth));
    measure();
    if (typeof ResizeObserver === 'undefined') {
      window.addEventListener('resize', measure);
      return () => window.removeEventListener('resize', measure);
    }
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [device?.serialNumber]);

  const model = binding.model;
  // Full-bleed: the drawing is as wide as the screen, so height follows the model's aspect.
  const faceplateHeight = plateWidth > 0
    ? Math.round(Math.max(120, plateWidth) * faceplateAspectFor(model))
    : 0;

  const handleRefresh = useCallback(() => {
    void refresh();
    void binding.refresh({ fromDevice: true });
  }, [refresh, binding]);

  // A channel of the previous device means nothing on the new one.
  useEffect(() => {
    setSelectedChannel(null);
  }, [device?.serialNumber]);

  useEffect(() => {
    if (binding.error) setMessage(binding.error, 'error');
  }, [binding.error, setMessage]);

  const handleToggleChannel = useCallback(
    async (channelId: string) => {
      const state = binding.states[channelId];
      if (state && !state.writable) {
        setMessage(
          `${channelId} is read-only${state.readOnlyReason ? ` — ${state.readOnlyReason}` : ''}`,
          'warning',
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
          'error',
        );
      }
    },
    [binding, setMessage],
  );

  const { outputsOnList, alarmLampCount, inputsOnCount } = deviceStateCounts(binding);
  const selected = selectedChannel ? (binding.states[selectedChannel] ?? null) : null;
  const diagnosticRows = bindingDiagnosticRows(binding, online, device?.serialNumber ?? null);
  const diag = binding.diagnostics;
  const fallbackReason = diag.isFallback
    ? diag.miniType != null
      ? `mini_type ${diag.miniType} (${diag.miniTypeName ?? '—'}) is not in the PRODUCT_* table`
      : diag.settingsTried && !diag.settingsOk
        ? `settings read failed: ${diag.settingsError ?? 'unknown error'}`
        : 'device settings not read'
    : null;

  const busy = binding.syncing || binding.loading;

  return (
    <>
      {attention ? (
        <section className="card" role="status">
          <div className="kv" style={{ borderBottom: 0, padding: 0 }}>
            <span className="k">Attention</span>
            <span className="v">{attention}</span>
          </div>
        </section>
      ) : null}

      <section className="card">
        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <span style={{ flex: 1, minWidth: 0 }}>
            <b style={{ display: 'block', font: '500 15px/20px var(--font)', color: 'var(--fg1)' }}>
              {device ? (device.nameShowOnTree || device.productName || `SN-${device.serialNumber}`) : 'No device selected'}
            </b>
            <span
              style={{
                display: 'block',
                font: 'var(--caption1)',
                color: 'var(--fg3)',
                marginTop: 2,
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              {device
                ? [
                    `SN ${device.serialNumber}`,
                    device.panelId != null ? `Panel ${device.panelId}` : '',
                    device.protocol ?? '',
                    device.ipAddress ?? '',
                  ]
                    .filter(Boolean)
                    .join(' · ')
                : 'Pick a device to see its faceplate'}
            </span>
          </span>
          <span className={online ? 'pill ok' : 'pill bad'}>{online ? 'Online' : 'Offline'}</span>
          <button
            type="button"
            className="icon-btn"
            onClick={handleRefresh}
            disabled={busy}
            title="Refresh — re-read device type, points and port activity"
            aria-label="Refresh device"
          >
            <ArrowClockwiseRegular style={{ fontSize: 16 }} />
          </button>
        </div>
        {device ? (
          <div className="tags" style={{ marginTop: 10 }}>
            <span className="tag">{model.isFallback ? 'Unresolved' : model.label}</span>
            <span className="tag mute">
              {`${model.inCount} UI / ${model.doCount} DO / ${model.aoCount} AO`}
            </span>
            {binding.lastUpdated ? (
              <span className="tag mute">{formatTime(binding.lastUpdated)}</span>
            ) : null}
          </div>
        ) : null}
      </section>

      <section
        style={{
          marginLeft: PLATE_BLEED,
          marginRight: PLATE_BLEED,
          background: 'var(--bg1)',
          borderTop: '1px solid var(--stroke2)',
          borderBottom: '1px solid var(--stroke2)',
          overflow: 'hidden',
        }}
      >
        <div ref={plateRef}>
          {device ? (
            <FaceplateHost
              device={device}
              online={online}
              model={model}
              states={binding.states}
              height={faceplateHeight || 240}
              writingChannel={binding.writingChannel}
              portActivity={binding.portActivity}
              onToggleChannel={handleToggleChannel}
              selectedChannel={selectedChannel}
              onSelectChannel={setSelectedChannel}
              noticeReason={fallbackReason}
              noticeDetail={diag.isFallback ? diag.detail : null}
            />
          ) : (
            <p className="muted" style={{ padding: 16, margin: 0 }}>
              No device selected — pick one from the device chip to see its faceplate.
            </p>
          )}
        </div>
      </section>

      <div className="section-head">
        <h2>Device state</h2>
        <span className="muted">{`${online ? 'Online' : 'Offline'} · ${formatTime(binding.lastUpdated)}`}</span>
      </div>
      <section className="card" title="Device state — matches the lamps on the faceplate">
        <div className="kv">
          <span className="k">Alarms</span>
          <span className="v">
            {alarmCount ?? '—'}
            <span className="muted" style={{ display: 'block', fontWeight: 400 }}>
              {alarmCount == null
                ? 'unavailable · all panels'
                : `${alarmCount === 0 ? 'all clear' : 'needs attention'} · all panels${
                    binding.channels.length > 0
                      ? ` · ${alarmLampCount} alarm lamp${alarmLampCount === 1 ? '' : 's'} (this device)`
                      : ''
                  }`}
            </span>
          </span>
        </div>
        <div className="kv">
          <span className="k">Outputs ON</span>
          <span className="v">
            {binding.outputsOn == null
              ? '—'
              : `${binding.outputsOn}${binding.outputsTotal != null ? ` / ${binding.outputsTotal}` : ''}`}
            {outputsOnList.length === 0 ? (
              <span className="muted" style={{ display: 'block', fontWeight: 400 }}>
                {binding.outputsTotal != null ? 'all off' : 'no output data'}
              </span>
            ) : null}
          </span>
        </div>
        {outputsOnList.length > 0 ? (
          <div className="tags" style={{ marginTop: 10 }}>
            {outputsOnList.slice(0, 6).map((state) => (
              <span key={state.id} className="tag ok" title={state.fullLabel || state.shortLabel || state.id}>
                {state.label !== state.id ? `${state.id} ${state.label}` : state.id}
              </span>
            ))}
            {outputsOnList.length > 6 ? (
              <span className="tag mute">{`+${outputsOnList.length - 6}`}</span>
            ) : null}
          </div>
        ) : null}
        <div className="kv">
          <span className="k">Inputs</span>
          <span className="v">
            {`${inputsOnCount} / ${model.inCount}`}
            <span className="muted" style={{ display: 'block', fontWeight: 400 }}>
              lamps lit — digital ON, analog OK
            </span>
          </span>
        </div>
        <div className="kv">
          <span className="k">Channels</span>
          <span className="v">
            {`${model.inCount} UI · ${model.doCount} DO · ${model.aoCount} AO`}
            <span className="muted" style={{ display: 'block', fontWeight: 400 }}>
              {model.isFallback ? 'default T3-BB layout' : model.label}
            </span>
          </span>
        </div>
      </section>

      {binding.error ? (
        <div className="hint" role="status">
          {binding.diagnostics.inputRows + binding.diagnostics.outputRows === 0
            ? 'Device read failed — no point rows cached in the database for this device yet.'
            : 'Device read failed — showing the last values from the database.'}
        </div>
      ) : null}

      <div className="section-head">
        <h2>Binding</h2>
        <span className="muted">tap a channel on the faceplate</span>
      </div>
      <section className="card" aria-label="Binding diagnostics">
        {diagnosticRows.map((row) => (
          <InfoLine key={row.label} label={row.label} value={row.value} />
        ))}
      </section>

      {selected ? (
        <>
          <div className="section-head">
            <h2>{`${selected.id} · ${KIND_LABEL[selected.kind]}`}</h2>
            <button type="button" className="link" onClick={() => setSelectedChannel(null)}>
              Close
            </button>
          </div>
          <section className="card" aria-label={`${selected.id} details`}>
            {channelInfoRows(selected).map((row) => (
              <InfoLine key={row.label} label={row.label} value={row.value} title={row.hint ?? row.value} />
            ))}
            {selected.kind === 'DO' && selected.pointType === 'output' ? (
              <button
                type="button"
                className="btn primary"
                style={{ width: '100%', marginTop: 12 }}
                disabled={!selected.writable || binding.writingChannel === selected.id}
                onClick={() => handleToggleChannel(selected.id)}
              >
                {selected.on ? 'Switch OFF' : 'Switch ON'}
              </button>
            ) : null}
          </section>
        </>
      ) : null}
    </>
  );
};
