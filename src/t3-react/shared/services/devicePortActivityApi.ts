/**
 * Port traffic counters — the MISC health block (Action 17 / entryType 96).
 *
 * `Str_MISC` (T3000/CM5/ud_str.h:1200-1222, parsed in global_function.cpp:5090-5150):
 *   0-1      flag[0] = 0x55, flag[1] = 0xff   (block marker — otherwise "old version, ignore")
 *   2-49     monitor_analog_block_num[12]
 *   50-97    monitor_digital_block_num[12]
 *   98-145   operation_time[12]
 *   146      flag1 = 0x55                       (network health block marker)
 *   147-158  com_rx[3]      uint32 LE  (COM1..COM3)
 *   159-170  com_tx[3]      uint32 LE
 *   171-176  collision[3]   uint16 LE
 *   177-182  packet_error[3] uint16 LE
 *   183-188  timeout[3]     uint16 LE
 *
 * The counters are cumulative — callers compare successive reads to light the
 * TX / RX lamps.
 *
 * Known firmware issue: the Action 17 READ_MISC response copies
 * `g_Device_Basic_Setting[...].all[m]` instead of the MISC block
 * (BacnetWebView.cpp, READ_MISC case). The block markers below therefore fail
 * on that build and this returns null — the lamps stay dark and the tooltip
 * says the firmware does not report traffic. Once the C++ copy is fixed the
 * lamps light without any webview change.
 */

import { T3Transport } from '@transport/core/T3Transport';
import { API_BASE_URL } from '@t3-react/config/constants';

export interface ComPortCounters {
  rx: number;
  tx: number;
  collision: number;
  packetError: number;
  timeout: number;
}

export interface PortActivitySnapshot {
  /** COM1, COM2, COM3 counters. */
  com: ComPortCounters[];
}

export interface DevicePortTarget {
  panelId?: number;
  objectInstance?: number;
}

const MISC_BYTES = 400;
const OFFSET_FLAG0 = 0;
const OFFSET_FLAG1 = 1;
const OFFSET_NETWORK_FLAG = 146;
const OFFSET_COM_RX = 147;
const OFFSET_COM_TX = 159;
const OFFSET_COLLISION = 171;
const OFFSET_PACKET_ERROR = 177;
const OFFSET_TIMEOUT = 183;
const COM_PORTS = 3;

function readUint32(bytes: number[], offset: number): number {
  return (
    ((bytes[offset] ?? 0) |
      ((bytes[offset + 1] ?? 0) << 8) |
      ((bytes[offset + 2] ?? 0) << 16) |
      ((bytes[offset + 3] ?? 0) << 24)) >>>
    0
  );
}

function readUint16(bytes: number[], offset: number): number {
  return (bytes[offset] ?? 0) | ((bytes[offset + 1] ?? 0) << 8);
}

/** Parse the 400-byte MISC block; null when the markers are not the health layout. */
export function parsePortActivity(all: number[]): PortActivitySnapshot | null {
  if (!Array.isArray(all) || all.length < MISC_BYTES) return null;
  if (all[OFFSET_FLAG0] !== 0x55 || all[OFFSET_FLAG1] !== 0xff) return null;
  if (all[OFFSET_NETWORK_FLAG] !== 0x55) return null;

  const com: ComPortCounters[] = [];
  for (let i = 0; i < COM_PORTS; i++) {
    com.push({
      rx: readUint32(all, OFFSET_COM_RX + i * 4),
      tx: readUint32(all, OFFSET_COM_TX + i * 4),
      collision: readUint16(all, OFFSET_COLLISION + i * 2),
      packetError: readUint16(all, OFFSET_PACKET_ERROR + i * 2),
      timeout: readUint16(all, OFFSET_TIMEOUT + i * 2),
    });
  }
  return { com };
}

/** Read the MISC health block from the device; null when unavailable. */
export async function readPortActivity(
  serialNumber: number,
  target?: DevicePortTarget
): Promise<PortActivitySnapshot | null> {
  const transport = new T3Transport({ apiBaseUrl: `${API_BASE_URL}/api` });
  await transport.connect('ffi');
  try {
    const resolved =
      target?.panelId && target?.objectInstance
        ? { panelId: target.panelId, objectInstance: target.objectInstance }
        : undefined;
    const resp: any = await transport.getDeviceMisc(serialNumber, resolved);
    if (!resp || resp.success === false) return null;
    const data: any = resp.data;
    const deviceData = data?.data?.device_data?.[0] || data?.device_data?.[0] || data;
    const all: number[] = Array.isArray(deviceData?.All) ? deviceData.All : [];
    return parsePortActivity(all);
  } finally {
    await transport.disconnect();
  }
}
