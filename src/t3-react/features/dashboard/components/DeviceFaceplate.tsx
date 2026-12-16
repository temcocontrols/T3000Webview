/**
 * DeviceFaceplate — the T3 controller faceplate drawing (native React DOM/CSS).
 *
 * No SVG artwork is loaded: every channel row, lamp, terminal, rocker and tag
 * cell is its own element, bound to the live channel state:
 *   - lamp    → .lampOn (value ON / healthy reading) or .lampAlarm (fault status)
 *   - rocker  → knob position follows the HOA / Auto-Manual state; click writes
 *               the digital output (read-only when the channel is not writable)
 *   - tags    → two write-on tag columns carry the user's channel labels
 *
 * This is the default faceplate for every device. The drawing follows the
 * resolved model's channel counts (inCount / doCount / aoCount): the T3-BB
 * sheet draws 32 UI / 12 DO / 12 AO, a TSTAT11 draws 10 UI / 5 DO / 2 AO, and
 * the row gap tightens when a model has more rows than the T3-BB slot.
 * Geometry is expressed on a 1040 × 1900 design canvas scaled to `height`.
 */
import React, { useMemo } from 'react';
import type { DeviceInfo } from '../../../shared/types/device';
import { buildChannelMap, resolveDeviceModelFromRecord } from '../../../shared/services/deviceModel';
import type { ChannelRef, DeviceModel } from '../../../shared/services/deviceModel';
import { formatChannelMode, formatChannelValue } from '../../../shared/services/faceplateBinding';
import type { ChannelState } from '../../../shared/services/faceplateBinding';
import type { PortActivityState } from '../../../shared/hooks/useDevicePortActivity';
import styles from './DeviceFaceplate.module.css';

export interface DeviceFaceplateProps {
  device: DeviceInfo | null;
  online?: boolean;
  /** Rendered faceplate height in px (design canvas is 1040 × 1900). */
  height?: number;
  /** Resolved model (from the binding hook); falls back to the device record. */
  model?: DeviceModel | null;
  /** Channel id → state (UI1, DO3, AO2 …). */
  states?: Record<string, ChannelState>;
  /** Channel whose rocker write is in flight. */
  writingChannel?: string | null;
  /** COM port traffic counters (MISC health block). */
  portActivity?: PortActivityState | null;
  onToggleChannel?: (channelId: string) => void;
}

/** Design canvas — all geometry in the CSS module is in these px. */
const DESIGN_WIDTH = 1040;
const DESIGN_HEIGHT = 1900;
const DEFAULT_HEIGHT = 900;
const TAG_COLUMNS = 2;

/** Height / width ratio of the drawing (1900 / 1040) — lets a host size it from its width. */
export const FACEPLATE_ASPECT = DESIGN_HEIGHT / DESIGN_WIDTH;

/** Blank design rows above the chassis (the body starts at y = 46) — trimmed so the unit sits at the top. */
const DESIGN_TOP_TRIM = 40;

const EARS = [
  { left: 18, top: 96 },
  { left: 948, top: 96 },
  { left: 18, top: 1654 },
  { left: 948, top: 1654 },
];

type FaceplatePort = {
  name: string;
  sub: string;
  kind: 'eth' | 'com' | 'usb';
  comIndex?: number;
};

const PORTS: FaceplatePort[] = [
  { name: 'ETH1', sub: '10/100', kind: 'eth' },
  { name: 'COM1', sub: 'RS485 MAIN', kind: 'com', comIndex: 0 },
  { name: 'COM2', sub: 'RS485 SUB', kind: 'com', comIndex: 1 },
  { name: 'COM3', sub: 'RS232', kind: 'com', comIndex: 2 },
  { name: 'USB', sub: 'OPTION', kind: 'usb' },
];

/** TX/RX lamp state + tooltip for one port. */
function portLampState(
  port: FaceplatePort,
  online: boolean,
  activity: PortActivityState | null
): { tx: boolean; rx: boolean; title: string } {
  if (port.kind === 'eth') {
    return {
      tx: online,
      rx: online,
      title: `${port.name} ${port.sub} — link ${online ? 'up' : 'down'}`,
    };
  }
  if (port.kind === 'com') {
    const index = port.comIndex ?? 0;
    const counters = activity?.counters?.[index];
    if (!activity?.available || !counters) {
      return {
        tx: false,
        rx: false,
        title: `${port.name} ${port.sub} — traffic counters not reported by this device`,
      };
    }
    return {
      tx: activity.tx[index] === true,
      rx: activity.rx[index] === true,
      title: `${port.name} ${port.sub} · RX ${counters.rx} · TX ${counters.tx} · err ${counters.packetError} · timeout ${counters.timeout} · collision ${counters.collision}`,
    };
  }
  return { tx: false, rx: false, title: `${port.name} ${port.sub} — no traffic counters` };
}

/** Rocker knob x-position inside the 76 px track: MAN-OFF / AUTO / MAN-ON. */
const KNOB_LEFT_OFF = 2;
const KNOB_LEFT_AUTO = 27;
const KNOB_LEFT_HAND = 52;

const Terminal: React.FC<{ className?: string }> = ({ className }) => (
  <span className={className ? `${styles.terminal} ${className}` : styles.terminal}>
    <span className={styles.terminalFace}>
      <span className={styles.terminalHole}>
        <span className={styles.terminalSlot} />
      </span>
    </span>
  </span>
);

function lampClassName(base: string, state: ChannelState | undefined): string {
  if (!state || !state.hasRow) return base;
  if (state.alarm) return `${base} ${styles.lampAlarm}`;
  if (state.on) return `${base} ${styles.lampOn}`;
  return base;
}

function knobPosition(state: ChannelState | undefined): number {
  if (!state) return KNOB_LEFT_AUTO;
  if (state.mode === 'off') return KNOB_LEFT_OFF;
  if (state.mode === 'hand') return KNOB_LEFT_HAND;
  return KNOB_LEFT_AUTO;
}

function knobClassName(state: ChannelState | undefined): string {
  if (!state || state.mode === 'auto' || state.mode === 'manual') return styles.knobAuto;
  return state.mode === 'hand' ? styles.knobHand : styles.knobOff;
}

function channelTooltip(state: ChannelState | undefined, id: string): string {
  if (!state) return id;
  const name = state.fullLabel || state.shortLabel;
  const parts: string[] = [id];
  if (name) parts.push(name);
  parts.push(formatChannelValue(state));
  if (state.kind === 'DO') parts.push(formatChannelMode(state.mode));
  if (state.alarm) parts.push(`fault: ${state.faultText ?? 'status'}`);
  if (state.readOnlyReason) parts.push(`read-only: ${state.readOnlyReason}`);
  return parts.join(' · ');
}

const TagColumn: React.FC<{
  className: string;
  cells: Array<ChannelRef | null>;
  states: Record<string, ChannelState>;
}> = ({ className, cells, states }) => (
  <div className={`${styles.tagCol} ${className}`}>
    <span className={styles.tagHead}>TAG</span>
    <div className={styles.tagBody}>
      {cells.map((ref, index) => {
        const state = ref ? states[ref.id] : undefined;
        return (
          <span
            key={ref?.id ?? `empty-${index}`}
            className={styles.tagCell}
            data-tag-row={index + 1}
            data-channel={ref?.id}
            title={ref ? channelTooltip(state, ref.id) : undefined}
          >
            {ref && state && (
              <>
                <span className={styles.tagId}>{ref.id}</span>
                {state.label !== ref.id && <span className={styles.tagLabel}>{state.label}</span>}
              </>
            )}
          </span>
        );
      })}
    </div>
  </div>
);

export const DeviceFaceplate: React.FC<DeviceFaceplateProps> = ({
  device,
  online = true,
  height = DEFAULT_HEIGHT,
  model: modelProp,
  states = {},
  writingChannel = null,
  portActivity = null,
  onToggleChannel,
}) => {
  const model = useMemo(
    () => modelProp ?? resolveDeviceModelFromRecord(device),
    [modelProp, device]
  );
  const channels = useMemo(() => (model ? buildChannelMap(model) : []), [model]);
  const uiChannels = useMemo(() => channels.filter((ref) => ref.kind === 'UI'), [channels]);
  const doChannels = useMemo(() => channels.filter((ref) => ref.kind === 'DO'), [channels]);
  const aoChannels = useMemo(() => channels.filter((ref) => ref.kind === 'AO'), [channels]);
  const tagColumns = useMemo(() => {
    const rows = Math.max(1, Math.ceil(channels.length / TAG_COLUMNS));
    return Array.from({ length: TAG_COLUMNS }, (_, column) =>
      Array.from({ length: rows }, (__, row) => channels[column * rows + row] ?? null)
    );
  }, [channels]);

  if (!device) {
    return (
      <div className={styles.empty}>
        No device selected — select a device in the device tree to see its faceplate.
      </div>
    );
  }

  if (!model) {
    return (
      <div className={styles.fallback}>
        <div className={styles.fallbackTitle}>{device.productName || 'Unknown model'}</div>
        <div className={styles.fallbackText}>
          Device type could not be resolved — no faceplate layout for this model.
        </div>
      </div>
    );
  }

  const scale = height / DESIGN_HEIGHT;
  const visibleHeight = Math.max(1, height - Math.round(DESIGN_TOP_TRIM * scale));
  const panel = device.panelId ?? device.panelNumber ?? 1;
  const unit = device.panelNumber ?? device.panelId ?? 1;
  const anyAlarm = Object.values(states).some((state) => state.alarm);
  // 30 px row + gap; the T3-BB slot is 32 UI rows / 24 output rows at gap 11.
  const uiGap = uiChannels.length > 32 ? Math.max(0, Math.floor(1312 / uiChannels.length) - 30) : 11;
  const outRowCount = doChannels.length + aoChannels.length;
  const outGap = outRowCount > 24 ? Math.max(0, Math.floor(1100 / outRowCount) - 30) : 11;
  // Brand area carries the unit's own label (e.g. T3-BB), not the T3000 logo.
  const unitLabel = (device.productName?.trim() || device.nameShowOnTree?.trim() || model.label || 'T3000').slice(0, 18);
  const brandFontSize = unitLabel.length <= 6 ? 60 : unitLabel.length <= 10 ? 44 : 30;

  return (
    <div className={styles.root}>
      <div className={styles.stage}>
        <div
          className={styles.viewport}
          style={{ width: Math.round(DESIGN_WIDTH * scale), height: visibleHeight }}
        >
          <div
            className={online ? styles.canvas : `${styles.canvas} ${styles.canvasOffline}`}
            style={{
              width: DESIGN_WIDTH,
              height: DESIGN_HEIGHT,
              transform: `scale(${scale}) translateY(-${DESIGN_TOP_TRIM}px)`,
            }}
          >
            {/* Chassis */}
            {EARS.map((ear, i) => (
              <span key={i} className={styles.ear} style={{ left: ear.left, top: ear.top }}>
                <span className={styles.screw} />
              </span>
            ))}
            <div className={styles.body} />
            <div className={styles.bevel} />
            <div className={styles.panel} />

            {/* Section badges */}
            <span className={`${styles.badge} ${styles.badgeInputs}`}>
              {`INPUTS 1-${model.inCount}`}
            </span>
            <span className={`${styles.badge} ${styles.badgeOutputs}`}>OUTPUTS DO / AO</span>

            {/* Inputs */}
            <div className={styles.uiList} style={{ gap: uiGap }}>
              {uiChannels.map((ref) => {
                const state = states[ref.id];
                return (
                  <div
                    key={ref.id}
                    className={styles.uiRow}
                    data-channel={ref.id}
                    data-state={state?.on ? 'on' : 'off'}
                    title={channelTooltip(state, ref.id)}
                  >
                    <span className={lampClassName(styles.uiLamp, state)} data-lamp={ref.id} />
                    <Terminal />
                    <span className={styles.uiLabel}>{ref.id}</span>
                  </div>
                );
              })}
            </div>

            {/* Write-on tag columns — user channel labels */}
            <TagColumn className={styles.tagColLeft} cells={tagColumns[0] ?? []} states={states} />
            <TagColumn className={styles.tagColRight} cells={tagColumns[1] ?? []} states={states} />

            {/* Outputs: DO rockers + AO 0-10V */}
            <div className={styles.outList} style={{ gap: outGap }}>
              {doChannels.map((ref) => {
                const state = states[ref.id];
                const busy = writingChannel === ref.id;
                const locked = !state || !state.writable || busy;
                const rockerClass = [
                  styles.rocker,
                  busy ? styles.rockerBusy : locked ? styles.rockerLocked : styles.rockerClickable,
                ].join(' ');

                return (
                  <div
                    key={ref.id}
                    className={styles.outRow}
                    data-channel={ref.id}
                    data-state={state?.on ? 'on' : 'off'}
                    title={channelTooltip(state, ref.id)}
                  >
                    <span className={styles.outLabel}>{ref.id}</span>
                    <span
                      className={rockerClass}
                      data-rocker={ref.id}
                      data-mode={state?.mode ?? 'auto'}
                      role="button"
                      tabIndex={0}
                      aria-disabled={locked}
                      aria-label={`${ref.id} ${state?.label ?? ''} ${
                        state ? (state.on ? 'on' : 'off') : 'no data'
                      }`}
                      onClick={() => {
                        if (!locked) onToggleChannel?.(ref.id);
                      }}
                      onKeyDown={(event) => {
                        if (locked) return;
                        if (event.key === 'Enter' || event.key === ' ') {
                          event.preventDefault();
                          onToggleChannel?.(ref.id);
                        }
                      }}
                    >
                      <span
                        className={`${styles.rockerKnob} ${knobClassName(state)}`}
                        style={{ left: knobPosition(state) }}
                      />
                    </span>
                    <Terminal className={styles.outTerminal} />
                    <span className={lampClassName(styles.outLamp, state)} data-lamp={ref.id} />
                  </div>
                );
              })}
              {aoChannels.map((ref) => {
                const state = states[ref.id];
                return (
                  <div
                    key={ref.id}
                    className={styles.outRow}
                    data-channel={ref.id}
                    data-state={state?.on ? 'on' : 'off'}
                    title={channelTooltip(state, ref.id)}
                  >
                    <span className={styles.outLabel}>{ref.id}</span>
                    <span className={styles.aoNote}>0-10V</span>
                    <Terminal className={styles.outTerminal} />
                    <span className={lampClassName(styles.outLamp, state)} data-lamp={ref.id} />
                  </div>
                );
              })}
            </div>

            {/* LCD + keypad */}
            <div className={styles.lcdBezel}>
              <div className={styles.lcdScreen}>
                <span className={styles.lcdModel}>{model.label}</span>
                <span className={styles.lcdLine}>{`PANEL ${panel}  UNIT ${unit}`}</span>
                <span className={styles.lcdLine}>{`RUN   ${channels.length} CH`}</span>
                <span className={styles.lcdLine}>{device.ipAddress || 'NO IP'}</span>
              </div>
              <div className={styles.keys}>
                <span className={styles.key}>{'◀'}</span>
                <span className={styles.key}>{'▶'}</span>
                <span className={styles.key}>{'✓'}</span>
              </div>
            </div>
            <span className={styles.bacnetText}>BACNET / MODBUS</span>

            {/* Ports block */}
            <div className={styles.portsPanel}>
              {PORTS.map((port, i) => {
                const lamp = portLampState(port, online, portActivity);
                return (
                  <div
                    key={port.name}
                    className={styles.portCard}
                    style={{ top: 18 + i * 74 }}
                    title={lamp.title}
                  >
                    <span className={styles.portName}>{port.name}</span>
                    <span className={styles.portSub}>{port.sub}</span>
                    <span
                      className={`${styles.portLamp} ${styles.portLampTx} ${
                        lamp.tx ? styles.lampOn : ''
                      }`}
                    />
                    <span
                      className={`${styles.portLamp} ${styles.portLampRx} ${
                        lamp.rx ? styles.lampOn : ''
                      }`}
                    />
                    <span className={`${styles.portLampLabel} ${styles.portLabelTx}`}>TX</span>
                    <span className={`${styles.portLampLabel} ${styles.portLabelRx}`}>RX</span>
                  </div>
                );
              })}
            </div>

            {/* Footer */}
            <span
              className={styles.brandTitle}
              style={{ fontSize: brandFontSize }}
              title={device.nameShowOnTree || device.productName || unitLabel}
            >
              {unitLabel}
            </span>
            <span className={styles.brandSub}>CONTROLLER</span>
            <span className={styles.modelLine}>{`MODEL:  ${model.label}`}</span>
            <span className={styles.chLine}>
              {`${channels.length} CH   ${model.inCount} UI / ${model.aoCount} AO / ${model.doCount} RO`}
            </span>
            <div className={styles.statusRow}>
              <span className={styles.statusItem}>
                <span className={`${styles.statusLed} ${styles.statusLedOn}`} />
                PWR
              </span>
              <span className={styles.statusItem}>
                <span className={`${styles.statusLed} ${online ? styles.statusLedOn : ''}`} />
                RUN
              </span>
              <span className={styles.statusItem}>
                <span className={`${styles.statusLed} ${anyAlarm ? styles.statusLedErr : ''}`} />
                ERR
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
