/**
 * Device type (hardware model) read — Action 17 / entryType 98 (READ_SETTING_COMMAND).
 *
 * Reads the 400-byte `Str_Setting_Info` block from the device and pulls out only
 * the fields the faceplate binding needs:
 *   byte 19  mini_type   (`PRODUCT_*`, global_define.h:1307-1345)
 *   byte 22  fw_main     firmware main version
 *   byte 23  fw_sub      firmware sub version
 *   byte 267 max_in      ESP32 dynamic input count   (fw >= 6.37)
 *   byte 268 max_out     ESP32 dynamic output count  (fw >= 6.37)
 *
 * One serial read per device is enough — the result is cached for a few minutes
 * and re-read only on an explicit refresh.
 */

import { T3Transport } from '@transport/core/T3Transport';
import { API_BASE_URL } from '@t3-react/config/constants';

export interface DeviceTypeInfo {
  miniType: number;
  fwMain: number;
  fwSub: number;
  maxIn: number;
  maxOut: number;
}

export interface DeviceTypeTarget {
  panelId?: number;
  objectInstance?: number;
}

const SETTINGS_BLOCK_BYTES = 400;
const CACHE_TTL_MS = 5 * 60_000;

const cache = new Map<number, { info: DeviceTypeInfo; at: number }>();

function toByte(value: unknown): number {
  const n = Number(value);
  return Number.isFinite(n) ? n : 0;
}

/** Cached type info, or null when missing / expired. */
export function getCachedDeviceTypeInfo(serialNumber: number): DeviceTypeInfo | null {
  const hit = cache.get(serialNumber);
  if (!hit) return null;
  if (Date.now() - hit.at > CACHE_TTL_MS) {
    cache.delete(serialNumber);
    return null;
  }
  return hit.info;
}

export function clearDeviceTypeCache(serialNumber?: number): void {
  if (serialNumber === undefined) cache.clear();
  else cache.delete(serialNumber);
}

/**
 * Read the settings block from the device and return its type fields.
 * Throws when the device did not return a full 400-byte block (busy / offline).
 */
export async function readDeviceTypeInfo(
  serialNumber: number,
  target?: DeviceTypeTarget
): Promise<DeviceTypeInfo> {
  const transport = new T3Transport({ apiBaseUrl: `${API_BASE_URL}/api` });
  await transport.connect('ffi');
  try {
    const resolved =
      target?.panelId && target?.objectInstance
        ? { panelId: target.panelId, objectInstance: target.objectInstance }
        : undefined;
    const resp: any = await transport.getDeviceSettings(serialNumber, resolved);

    if (!resp || resp.success === false) {
      throw new Error(resp?.error || resp?.data?.error || 'Device returned an error response');
    }
    const data: any = resp.data;
    const deviceData = data?.data?.device_data?.[0] || data?.device_data?.[0] || data;
    const all: number[] = Array.isArray(deviceData?.All) ? deviceData.All : [];
    if (all.length < SETTINGS_BLOCK_BYTES) {
      throw new Error(
        `Settings read returned ${all.length} bytes (${SETTINGS_BLOCK_BYTES} expected) — device may be busy or offline`
      );
    }

    const info: DeviceTypeInfo = {
      miniType: toByte(all[19]),
      fwMain: toByte(all[22]),
      fwSub: toByte(all[23]),
      maxIn: toByte(all[267]),
      maxOut: toByte(all[268]),
    };
    cache.set(serialNumber, { info, at: Date.now() });
    return info;
  } finally {
    await transport.disconnect();
  }
}
