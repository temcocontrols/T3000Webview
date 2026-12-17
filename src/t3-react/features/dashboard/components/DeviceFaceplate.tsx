/**
 * DeviceFaceplate — the T3 controller faceplate drawing (native React DOM/CSS).
 *
 * Layout follows the T3-BB high-fidelity panel drawing: two channel columns that
 * share the same top edge and row pitch —
 *   - inputs  : terminal (2 screws) · status dot · label strip · value box     (1..N)
 *   - outputs : label strip · value box · status dot · rocker · HOA · terminal (1..M)
 * The port rows (ETH / COM1 / COM2 / RS232 / USB) hang below the output column;
 * the WIFI OPTION panel, the status LED row (POWER / HEARTBEAT / FUSE) and the
 * T3000 CONTROLLER / MODEL footer run across the bottom.
 *
 * No SVG artwork is loaded: every row, lamp, terminal, rocker and label strip is
 * its own element, bound to the live channel state:
 *   - lamp    → .lampOn (value ON / healthy reading) or .lampAlarm (fault status)
 *   - rocker  → two-position switch: knob right when the output is ON, left when
 *               OFF; click writes the digital output (read-only when not writable)
 *   - strip   → write-on label cell carrying the user's channel label
 *
 * The drawing follows the resolved model's channel counts (inCount / doCount /
 * aoCount): the T3-BB sheet draws 32 UI / 12 DO / 12 AO, a TSTAT11 draws 10 UI /
 * 5 DO / 2 AO, and the row gap tightens when a model has more rows than the
 * T3-BB slot. Geometry is expressed on a 1040 × 1996 design canvas scaled to
 * `height`.
 */
import React, { useMemo } from 'react';
import { ErrorCircleRegular, InfoRegular } from '@fluentui/react-icons';
import type { DeviceInfo } from '../../../shared/types/device';
import { buildChannelMap, resolveDeviceModelFromRecord } from '../../../shared/services/deviceModel';
import type { DeviceModel } from '../../../shared/services/deviceModel';
import { formatChannelMode, formatChannelValue, formatHoaPosition } from '../../../shared/services/faceplateBinding';
import type { ChannelState, HoaPosition } from '../../../shared/services/faceplateBinding';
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
  /** Channel id whose info card is open (highlighted on the drawing). */
  selectedChannel?: string | null;
  /** Clicking a channel row / tag cell asks the host to show its info. */
  onSelectChannel?: (channelId: string) => void;
  /** Short reason the model is unresolved (read error / unknown mini_type). */
  noticeReason?: string | null;
  /** Full resolution detail (shown as the bar's tooltip). */
  noticeDetail?: string | null;
}

/** Row class: always base, plus pointer + selected highlight when the host allows picking. */
function rowClass(
  base: string,
  id: string,
  selected: string | null | undefined,
  onSelect: ((channelId: string) => void) | undefined
): string {
  return [
    base,
    onSelect ? styles.channelPick : '',
    selected === id ? styles.channelSelected : '',
  ]
    .filter(Boolean)
    .join(' ');
}

/** Design canvas — all geometry in the CSS module is in these px. */
const DESIGN_WIDTH = 1040;
const DESIGN_HEIGHT = 1996;
const DEFAULT_HEIGHT = 900;
/** Channel row height on the drawing (row pitch = ROW_HEIGHT + the list gap). */
const ROW_HEIGHT = 32;
/** Default gap between two channel rows. */
const ROW_GAP = 12;

/** Height / width ratio of the drawing (1996 / 1040) — lets a host size it from its width. */
export const FACEPLATE_ASPECT = DESIGN_HEIGHT / DESIGN_WIDTH;

/** First channel row (`inList` / `outList` top in the CSS) — both columns share it. */
const LIST_TOP = 190;
/** Input slot of the T3-BB list: 32 UI rows @ 32 px + 31 gaps @ 12 px. */
const IN_SLOT_HEIGHT = 32 * ROW_HEIGHT + 31 * ROW_GAP;
/** Output slot: 24 rows (12 DO + 12 AO) @ 32 px + 23 gaps @ 12 px. */
const OUT_SLOT_HEIGHT = 24 * ROW_HEIGHT + 23 * ROW_GAP;
/** Gap between the output list and the port rows below it. */
const PORTS_GAP = 28;
/** Port rows: pitch and block height (ETH, COM1, COM2, RS232, USB). */
const PORTS_ROW_PITCH = 65;
const PORTS_HEIGHT = 4 * PORTS_ROW_PITCH + 58;
/** Lowest content row of the full T3-BB drawing (input column bottom). */
const CONTENT_BOTTOM_FULL = Math.max(
  LIST_TOP + IN_SLOT_HEIGHT,
  LIST_TOP + OUT_SLOT_HEIGHT + PORTS_GAP + PORTS_HEIGHT
);

/** Row gaps + vertical compaction for a model. */
export interface FaceplateGeometry {
  uiGap: number;
  outGap: number;
  /** How far the bottom block (WIFI panel, status LEDs, footer) moves up on a short model. */
  shift: number;
  /** Top of the port rows — they follow the output list, not the input list. */
  portsTop: number;
  /** Drawing height in design px (1996 for a full T3-BB, less for a TSTAT11 …). */
  designHeight: number;
}

/**
 * Fewer rows → shorter drawing: the port rows follow the output list, the bottom
 * block slides up by the unused rows and the whole canvas shrinks by the same amount.
 */
export function faceplateGeometry(model: DeviceModel | null): FaceplateGeometry {
  const inCount = model?.inCount ?? 0;
  const outCount = (model?.doCount ?? 0) + (model?.aoCount ?? 0);
  const uiGap =
    inCount > 32
      ? Math.max(0, Math.floor(IN_SLOT_HEIGHT / Math.max(1, inCount)) - ROW_HEIGHT)
      : ROW_GAP;
  const outGap =
    outCount > 24
      ? Math.max(0, Math.floor(OUT_SLOT_HEIGHT / Math.max(1, outCount)) - ROW_HEIGHT)
      : ROW_GAP;
  const uiHeight = inCount > 0 ? inCount * ROW_HEIGHT + (inCount - 1) * uiGap : 0;
  const outHeight = outCount > 0 ? outCount * ROW_HEIGHT + (outCount - 1) * outGap : 0;
  const portsTop = LIST_TOP + outHeight + PORTS_GAP;
  const contentBottom = Math.max(LIST_TOP + uiHeight, portsTop + PORTS_HEIGHT);
  const shift = Math.max(0, CONTENT_BOTTOM_FULL - contentBottom);
  return { uiGap, outGap, shift, portsTop, designHeight: DESIGN_HEIGHT - shift };
}

/** Height / width ratio of the drawing for this model (used by the host to size it). */
export function faceplateAspectFor(model: DeviceModel | null): number {
  return faceplateGeometry(model).designHeight / DESIGN_WIDTH;
}

/** Blank design rows above the chassis (the body starts at y = 46) — trimmed so the unit sits at the top. */
const DESIGN_TOP_TRIM = 40;

type FaceplatePort = {
  name: string;
  sub: string;
  kind: 'eth' | 'com' | 'usb';
  comIndex?: number;
};

const PORTS: FaceplatePort[] = [
  { name: 'ETH', sub: 'ETHERNET 10/100', kind: 'eth' },
  { name: 'COM1', sub: 'RS485 MAIN', kind: 'com', comIndex: 0 },
  { name: 'COM2', sub: 'RS485 SUB', kind: 'com', comIndex: 1 },
  { name: 'RS232', sub: 'RS232', kind: 'com', comIndex: 2 },
  { name: 'USB', sub: 'USB OPTION', kind: 'usb' },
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

/** Rocker knob x-position inside the 40 px track: OFF (left) / ON (right). */
const KNOB_LEFT_OFF = 2;
const KNOB_LEFT_ON = 17;

/** Deterministic cross-slot angle (degrees): every screw sits at a different angle. */
function screwAngle(seed: number): number {
  const v = Math.sin((seed + 1) * 12.9898) * 43758.5453;
  return Math.round((v - Math.floor(v)) * 180);
}

/** Two-screw terminal block; each head is a '+' cross slot at its own angle. */
const Terminal: React.FC<{ seed: number }> = ({ seed }) => (
  <span className={styles.terminal}>
    <span
      className={styles.screwHole}
      style={{ transform: `rotate(${screwAngle(seed)}deg)` }}
    />
    <span
      className={styles.screwHole}
      style={{ transform: `rotate(${screwAngle(seed + 17)}deg)` }}
    />
  </span>
);

/** Connector glyph of a port row: RJ45 socket, 3-screw terminal or USB slot. */
const PortIcon: React.FC<{ kind: FaceplatePort['kind'] }> = ({ kind }) => (
  <span className={styles.portIcon}>
    {kind === 'eth' && <span className={styles.portSocket} />}
    {kind === 'com' && (
      <>
        <span className={styles.portScrew} />
        <span className={styles.portScrew} />
        <span className={styles.portScrew} />
      </>
    )}
    {kind === 'usb' && <span className={styles.portSlot} />}
  </span>
);

function lampClassName(base: string, state: ChannelState | undefined): string {
  if (!state || !state.hasRow) return base;
  if (state.alarm) return `${base} ${styles.lampAlarm}`;
  if (state.on) return `${base} ${styles.lampOn}`;
  return base;
}

function knobPosition(state: ChannelState | undefined): number {
  return state?.on ? KNOB_LEFT_ON : KNOB_LEFT_OFF;
}

function knobClassName(state: ChannelState | undefined): string {
  return state?.on ? styles.knobOn : styles.knobOff;
}

function valueClassName(base: string, state: ChannelState | undefined): string {
  if (!state || !state.hasRow) return base;
  return state.alarm ? `${base} ${styles.valueAlarm}` : base;
}

function channelTooltip(state: ChannelState | undefined, id: string): string {
  if (!state) return id;
  const name = state.fullLabel || state.shortLabel;
  const parts: string[] = [id];
  if (name) parts.push(name);
  parts.push(formatChannelValue(state));
  if (state.kind === 'DO') {
    parts.push(`Auto/Manual ${formatChannelMode(state.mode)}`);
    parts.push(`HOA switch ${formatHoaPosition(state.hwSwitch)}`);
  }
  if (state.alarm) parts.push(`fault: ${state.faultText ?? 'status'}`);
  if (state.readOnlyReason) parts.push(`read-only: ${state.readOnlyReason}`);
  return parts.join(' · ');
}

/**
 * SVG abstraction of the metal Hand-Off-Auto switch on the board: a warm-grey peg
 * standing proud of a dark slot — the top face (depth 2.2) and the right side face
 * make it read as a 3D block from the front, as in the panel photo. Colours are the
 * photo samples lifted a little towards white:
 * top #ded7cd · front #c6bdb1 · side #a79d92 · groove #b8afa3 · slot #120e0d.
 *
 * The slot spans the whole switch plate, so the peg's three detents (left / middle /
 * right) are visible: it sits where the switch really is.
 */
const HoaSwitchGlyph: React.FC<{ className?: string; knobX: number }> = ({ className, knobX }) => (
  <svg
    className={className ?? styles.hoaGlyph}
    viewBox="0 0 46 18"
    aria-hidden="true"
    focusable="false"
  >
    <rect x="0.5" y="6.6" width="45" height="10.8" rx="2.2" fill="#120e0d" stroke="#3a3532" strokeWidth="0.7" />
    <rect x="1.5" y="7.2" width="43" height="1.9" rx="0.9" fill="#000000" opacity="0.55" />
    <g transform={`translate(${knobX},0)`}>
      <ellipse cx="5.8" cy="16" rx="6.2" ry="1" fill="#2b2220" opacity="0.75" />
      <polygon points="0.8,5.4 3,3 13,3 10.8,5.4" fill="#ded7cd" />
      <polygon points="10.8,5.4 13,3 13,13.2 10.8,15.6" fill="#a79d92" />
      <rect x="0.8" y="5.4" width="10" height="10.2" rx="1.1" fill="#c6bdb1" />
      <rect x="4.5" y="6.8" width="2.6" height="6.4" rx="0.9" fill="#b8afa3" />
    </g>
  </svg>
);

/** Where the peg really sits in the slot: Hand = left, Off = middle, Auto = right. */
const HOA_KNOB_X: Record<HoaPosition, number> = { hand: 0.7, off: 16.1, auto: 31.5 };

/**
 * Physical Hand-Off-Auto switch on the board (`hw_switch_status`): the slot plate
 * with the metal peg at its real detent — Hand (left) / Off (middle) / Auto (right),
 * read against the printed H O A caption above the column. Anything that is not
 * Auto is marked in red with a glow.
 */
const HoaSwitch: React.FC<{ id: string; position: HoaPosition | null }> = ({ id, position }) => {
  const manual = position === 'hand' || position === 'off';
  return (
    <span
      className={manual ? `${styles.hoaSwitch} ${styles.hoaSwitchManual}` : styles.hoaSwitch}
      data-hoa={id}
      data-hoa-pos={position ?? 'none'}
      data-hoa-manual={manual ? 'true' : undefined}
      title={`HOA switch on the board (hardware): ${formatHoaPosition(position)}`}
    >
      <HoaSwitchGlyph knobX={position ? HOA_KNOB_X[position] : HOA_KNOB_X.off} />
    </span>
  );
};

export const DeviceFaceplate: React.FC<DeviceFaceplateProps> = ({
  device,
  online = true,
  height = DEFAULT_HEIGHT,
  model: modelProp,
  states = {},
  writingChannel = null,
  portActivity = null,
  onToggleChannel,
  selectedChannel = null,
  onSelectChannel,
  noticeReason = null,
  noticeDetail = null,
}) => {
  const model = useMemo(
    () => modelProp ?? resolveDeviceModelFromRecord(device),
    [modelProp, device]
  );
  const channels = useMemo(() => (model ? buildChannelMap(model) : []), [model]);
  const uiChannels = useMemo(() => channels.filter((ref) => ref.kind === 'UI'), [channels]);
  const doChannels = useMemo(() => channels.filter((ref) => ref.kind === 'DO'), [channels]);
  const aoChannels = useMemo(() => channels.filter((ref) => ref.kind === 'AO'), [channels]);
  // Output rows are numbered continuously: DO1..DOn = 1..n, then AO = n+1.. (A13..A24 on a T3-BB).
  const outputRows = useMemo(() => [...doChannels, ...aoChannels], [doChannels, aoChannels]);
  const geometry = useMemo(() => faceplateGeometry(model), [model]);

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

  // Nothing to draw: either the type was never resolved (settings not loaded / no
  // matching model) or the device type has no I/O channels at all (e.g. T3-Nano,
  // mini_type 8 MINIPANELARM_NB → BACNET_ROUTER_IN/OUT = 0). Never show a blank panel.
  const channelCount = model.inCount + model.doCount + model.aoCount;
  if (model.isFallback || channelCount === 0) {
    const unresolved = model.isFallback;
    const typeBits = [
      model.label && !unresolved ? model.label : '',
      model.miniType != null ? `mini_type ${model.miniType}` : '',
      model.productClassId != null ? `class ${model.productClassId}` : '',
      `${model.inCount} UI / ${model.doCount} DO / ${model.aoCount} AO`,
    ].filter(Boolean);
    return (
      <div
        className={`${styles.noticeBar} ${unresolved ? styles.noticeBarError : styles.noticeBarInfo}`}
        role="status"
        data-faceplate-notice={unresolved ? 'unresolved' : 'no-channels'}
        title={unresolved ? noticeDetail ?? undefined : undefined}
      >
        <span className={styles.noticeIcon}>
          {unresolved ? <ErrorCircleRegular /> : <InfoRegular />}
        </span>
        <div className={styles.noticeBody}>
          <span className={styles.noticeTitle}>
            {unresolved ? 'Device type not loaded' : `${model.label} has no input or output channels`}
          </span>
          <span className={styles.noticeText}>
            {unresolved
              ? 'The device type could not be resolved. Press Refresh to read the device again.'
              : 'This device type has no I/O channels on the firmware device sheet, so there is nothing to draw.'}
          </span>
          {unresolved && noticeReason && <span className={styles.noticeReason}>{noticeReason}</span>}
        </div>
        {!unresolved && <span className={styles.noticeMeta}>{typeBits.join(' · ')}</span>}
      </div>
    );
  }

  const { uiGap, outGap, shift, portsTop, designHeight } = geometry;
  const scale = height / designHeight;
  const visibleHeight = Math.max(1, height - Math.round(DESIGN_TOP_TRIM * scale));
  const anyAlarm = Object.values(states).some((state) => state.alarm);
  const outputTotal = model.doCount + model.aoCount;

  return (
    <div className={styles.root}>
      <div className={styles.stage}>
        <div
          className={styles.viewport}
          style={{ width: Math.round(DESIGN_WIDTH * scale), height: visibleHeight }}
        >
          <div
            className={online ? styles.canvas : `${styles.canvas} ${styles.canvasOffline}`}
            style={
              {
                width: DESIGN_WIDTH,
                height: designHeight,
                transform: `scale(${scale}) translateY(-${DESIGN_TOP_TRIM}px)`,
                '--fp-shift': `${shift}px`,
              } as React.CSSProperties
            }
          >
            {/* Chassis */}
            <div className={styles.body} />
            <div className={styles.bevel} />
            <div className={styles.panel} />

            {/* Section badges */}
            <span className={`${styles.badge} ${styles.badgeInputs}`}>
              {`INPUTS 1-${model.inCount}`}
            </span>
            <span className={`${styles.badge} ${styles.badgeOutputs}`}>
              {outputTotal > 0 ? `OUTPUTS 1-${outputTotal}` : 'OUTPUTS DO / AO'}
            </span>
            {doChannels.length > 0 && (
              <span
                className={styles.hoaHead}
                title="H = Hand (MAN-ON) · O = Off (MAN-OFF) · A = Auto — the printed legend of the switch column"
              >
                {(['H', 'O', 'A'] as const).map((letter) => (
                  <span key={letter} className={styles.hoaHeadLetter}>
                    {letter}
                  </span>
                ))}
              </span>
            )}

            {/* Inputs — terminal · status dot · label strip · value box */}
            <div className={styles.inList} style={{ gap: uiGap }}>
              {uiChannels.map((ref, index) => {
                const state = states[ref.id];
                return (
                  <div
                    key={ref.id}
                    className={rowClass(styles.inRow, ref.id, selectedChannel, onSelectChannel)}
                    data-channel={ref.id}
                    data-tag-row={index + 1}
                    data-state={state?.on ? 'on' : 'off'}
                    data-selected={selectedChannel === ref.id ? 'true' : undefined}
                    title={channelTooltip(state, ref.id)}
                    onClick={onSelectChannel ? () => onSelectChannel(ref.id) : undefined}
                  >
                    <Terminal seed={index} />
                    <span className={lampClassName(styles.inLamp, state)} data-lamp={ref.id} />
                    <span className={styles.labelStrip}>
                      <span className={styles.rowNo}>{index + 1}.</span>
                      <span className={styles.rowText}>{state?.label ?? ref.id}</span>
                    </span>
                    <span className={valueClassName(styles.valueBox, state)}>
                      {formatChannelValue(state)}
                    </span>
                  </div>
                );
              })}
            </div>

            {/* Outputs — label strip · value box · software switch · hardware HOA · LED · terminal */}
            <div className={styles.outList} style={{ gap: outGap }}>
              {outputRows.map((ref, index) => {
                const state = states[ref.id];
                const isDo = ref.kind === 'DO';
                const busy = writingChannel === ref.id;
                const locked = !state || !state.writable || busy;
                const rockerClass = [
                  styles.rocker,
                  busy ? styles.rockerBusy : locked ? styles.rockerLocked : styles.rockerClickable,
                ].join(' ');

                return (
                  <div
                    key={ref.id}
                    className={rowClass(styles.outRow, ref.id, selectedChannel, onSelectChannel)}
                    data-channel={ref.id}
                    data-tag-row={index + 1}
                    data-state={state?.on ? 'on' : 'off'}
                    data-selected={selectedChannel === ref.id ? 'true' : undefined}
                    title={channelTooltip(state, ref.id)}
                    onClick={onSelectChannel ? () => onSelectChannel(ref.id) : undefined}
                  >
                    <span className={styles.labelStrip}>
                      <span className={styles.rowNo}>{index + 1}.</span>
                      <span className={styles.rowText}>{state?.label ?? ref.id}</span>
                    </span>
                    <span className={valueClassName(styles.valueBox, state)}>
                      {formatChannelValue(state)}
                    </span>
                    <span className={styles.switchZone}>
                      {isDo ? (
                        <>
                          <span
                            className={rockerClass}
                            data-rocker={ref.id}
                            data-mode={state?.mode ?? 'auto'}
                            data-auto-manual={state?.autoManual ? 'manual' : 'auto'}
                            role="button"
                            tabIndex={0}
                            aria-disabled={locked}
                            aria-label={`${ref.id} ${state?.label ?? ''} ${
                              state ? (state.on ? 'on' : 'off') : 'no data'
                            }`}
                            onClick={(event) => {
                              event.stopPropagation();
                              if (!locked) onToggleChannel?.(ref.id);
                            }}
                            onKeyDown={(event) => {
                              if (locked) return;
                              if (event.key === 'Enter' || event.key === ' ') {
                                event.preventDefault();
                                event.stopPropagation();
                                onToggleChannel?.(ref.id);
                              }
                            }}
                          >
                            <span
                              className={`${styles.rockerKnob} ${knobClassName(state)}`}
                              style={{ left: knobPosition(state) }}
                            />
                          </span>
                          <HoaSwitch id={ref.id} position={state?.hwSwitch ?? null} />
                        </>
                      ) : (
                        <span className={styles.aoNote}>0-10V</span>
                      )}
                    </span>
                    {/* final output state: lit = ON, dark = OFF, 50 % dim for analog outputs */}
                    <span
                      className={[
                        lampClassName(styles.outLamp, state),
                        ref.kind === 'AO' ? styles.lampAnalog : '',
                      ]
                        .filter(Boolean)
                        .join(' ')}
                      data-lamp={ref.id}
                    />
                    <Terminal seed={index + 64} />
                  </div>
                );
              })}
            </div>

            {/* Port rows — follow the output column */}
            <div className={styles.portsPanel} style={{ top: portsTop }}>
              {PORTS.map((port, i) => {
                const lamp = portLampState(port, online, portActivity);
                return (
                  <div
                    key={port.name}
                    className={styles.portRow}
                    style={{ top: i * PORTS_ROW_PITCH }}
                    title={lamp.title}
                  >
                    <span className={styles.portName}>{port.name}</span>
                    <span className={styles.portSub}>{port.sub}</span>
                    <PortIcon kind={port.kind} />
                    <span
                      className={`${styles.portLamp} ${styles.portLampTx} ${
                        lamp.tx ? styles.lampOn : ''
                      }`}
                    />
                    <span className={`${styles.portLampLabel} ${styles.portLabelTx}`}>TX</span>
                    <span
                      className={`${styles.portLamp} ${styles.portLampRx} ${
                        lamp.rx ? styles.lampOn : ''
                      }`}
                    />
                    <span className={`${styles.portLampLabel} ${styles.portLabelRx}`}>RX</span>
                  </div>
                );
              })}
            </div>

            {/* WIFI option panel */}
            <div className={styles.wifiPanel}>
              <span className={styles.wifiTitle}>WIFI OPTION</span>
              <span className={styles.wifiText}>Optional WiFi module</span>
              <span className={styles.wifiTextDim}>
                Module status is not reported by this device
              </span>
              <span className={styles.wifiModule} />
              <span className={styles.wifiLedRow} style={{ top: 46 }}>
                <span className={styles.wifiLed} />
                WIFI POWER
              </span>
              <span className={styles.wifiLedRow} style={{ top: 78 }}>
                <span className={styles.wifiLed} />
                LINK
              </span>
              <span className={styles.wifiLedRow} style={{ top: 110 }}>
                <span className={styles.wifiLed} />
                ALARM
              </span>
            </div>

            {/* Status LED row */}
            <div className={styles.statusRow}>
              <span className={styles.powerGlyph} />
              <span className={styles.statusItem}>
                <span className={`${styles.statusLed} ${online ? styles.statusLedOn : ''}`} />
                POWER
              </span>
              <span className={styles.statusItem}>
                <span
                  className={`${styles.statusLed} ${online ? styles.statusLedOn : ''} ${
                    online ? styles.statusLedPulse : ''
                  }`}
                />
                HEARTBEAT
              </span>
              <span className={styles.statusItem}>
                <span
                  className={`${styles.statusLed} ${
                    anyAlarm ? styles.statusLedErr : styles.statusLedOn
                  }`}
                />
                FUSE
              </span>
            </div>

            {/* Footer */}
            <span
              className={styles.brandTitle}
              title={device.nameShowOnTree || device.productName || model.label}
            >
              T3000
            </span>
            <span className={styles.brandSub}>CONTROLLER</span>
            <span className={styles.modelLine}>{`MODEL:  ${model.label}`}</span>
            <span className={styles.chLine}>
              {`${channels.length} CH   ${model.inCount} UI / ${model.aoCount} AO / ${model.doCount} RO`}
            </span>
            <span className={styles.bacnetText}>BACnet / Modbus</span>
          </div>
        </div>
      </div>
    </div>
  );
};
