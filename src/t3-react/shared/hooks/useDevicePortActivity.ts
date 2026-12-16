/**
 * useDevicePortActivity — TX / RX activity for the COM ports on the faceplate.
 *
 * The MISC counters are cumulative, so "receiving" is a rising counter since the
 * previous read. The lamps are driven from those deltas (lit for one interval
 * after traffic). When the firmware does not return the MISC health block the
 * hook reports `available: false` and backs off to a slow retry.
 */

import { useEffect, useRef, useState } from 'react';
import type { DeviceInfo } from '../types/device';
import { readPortActivity } from '../services/devicePortActivityApi';
import type { ComPortCounters } from '../services/devicePortActivityApi';

/** Traffic counters are a heavier read than the point poll — 30 s is enough for a lamp. */
export const PORT_ACTIVITY_POLL_MS = 30_000;
/** Retry interval after the firmware answered without a valid MISC block. */
const UNAVAILABLE_RETRY_MS = 60_000;

export interface PortActivityState {
  /** True when the device returned a valid MISC health block. */
  available: boolean;
  /** COM1..COM3: traffic seen since the previous read. */
  tx: boolean[];
  rx: boolean[];
  counters: ComPortCounters[] | null;
}

export interface UseDevicePortActivityOptions {
  online: boolean;
  poll?: boolean;
  /** Bump to force an immediate read (explicit refresh). */
  refreshKey?: number;
}

export const EMPTY_PORT_ACTIVITY: PortActivityState = {
  available: false,
  tx: [false, false, false],
  rx: [false, false, false],
  counters: null,
};

export function useDevicePortActivity(
  device: DeviceInfo | null,
  options: UseDevicePortActivityOptions
): PortActivityState {
  const { online } = options;
  const poll = options.poll ?? true;
  const refreshKey = options.refreshKey ?? 0;
  const serial = device?.serialNumber ?? null;
  const panelId = device ? (device.panelNumber ?? device.panelId) : undefined;
  const objectInstance = device?.objectInstance;
  const subDevice =
    !!device && Number(device.parentSerialNumber ?? device.noteParentSerialNumber ?? 0) > 0;

  const [state, setState] = useState<PortActivityState>(EMPTY_PORT_ACTIVITY);
  const prevRef = useRef<ComPortCounters[] | null>(null);
  const inFlightRef = useRef(false);
  const serialRef = useRef<number | null>(serial);
  const backoffUntilRef = useRef(0);

  useEffect(() => {
    serialRef.current = serial;
    prevRef.current = null;
    backoffUntilRef.current = 0;
    setState(EMPTY_PORT_ACTIVITY);
  }, [serial]);

  useEffect(() => {
    // An explicit refresh clears the back-off so the read happens right away.
    backoffUntilRef.current = 0;
  }, [refreshKey]);

  useEffect(() => {
    if (serial == null || !online || subDevice) return;
    let cancelled = false;

    const read = async () => {
      if (inFlightRef.current) return;
      if (Date.now() < backoffUntilRef.current) return;
      inFlightRef.current = true;
      try {
        const snapshot = await readPortActivity(serial, { panelId, objectInstance });
        if (cancelled || serialRef.current !== serial) return;
        if (!snapshot) {
          // Firmware did not hand back the MISC health block — slow retry, lamps dark.
          prevRef.current = null;
          backoffUntilRef.current = Date.now() + UNAVAILABLE_RETRY_MS;
          setState((prev) => (prev.available ? EMPTY_PORT_ACTIVITY : prev));
          return;
        }
        backoffUntilRef.current = 0;
        const previous = prevRef.current;
        prevRef.current = snapshot.com;
        setState({
          available: true,
          tx: snapshot.com.map((port, i) => (previous ? port.tx > (previous[i]?.tx ?? 0) : false)),
          rx: snapshot.com.map((port, i) => (previous ? port.rx > (previous[i]?.rx ?? 0) : false)),
          counters: snapshot.com,
        });
      } catch {
        if (cancelled || serialRef.current !== serial) return;
        prevRef.current = null;
        backoffUntilRef.current = Date.now() + UNAVAILABLE_RETRY_MS;
        setState((prev) => (prev.available ? EMPTY_PORT_ACTIVITY : prev));
      } finally {
        inFlightRef.current = false;
      }
    };

    void read();
    if (!poll) {
      return () => {
        cancelled = true;
      };
    }
    const id = setInterval(() => {
      void read();
    }, PORT_ACTIVITY_POLL_MS);
    return () => {
      cancelled = true;
      clearInterval(id);
    };
  }, [serial, online, subDevice, poll, panelId, objectInstance, refreshKey]);

  return state;
}
