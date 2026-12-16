/**
 * Faceplate model registry — compatibility wrapper.
 *
 * Model resolution (mini_type → counts → drawing) now lives in
 * `deviceModel.ts` / `useDeviceModel`. The hardware type is read from the
 * device settings (Action 17 / entryType 98, settings byte 19) and cached;
 * `getFaceplateModel` here only does the device-record / product-name lookup
 * and is kept for callers that have no device context.
 */

import type { DeviceInfo } from '../types/device';
import { resolveDeviceModelFromRecord } from './deviceModel';
import type { DeviceModel, FaceplateLayoutId } from './deviceModel';

/** @deprecated use `DeviceModel` from `deviceModel.ts`. */
export type FaceplateModel = DeviceModel;

/** @deprecated use `FaceplateLayoutId` from `deviceModel.ts`. */
export type FaceplateModelId = FaceplateLayoutId;

/** @deprecated use `useDeviceModel` / `resolveDeviceModel` from `deviceModel.ts`. */
export function getFaceplateModel(device?: DeviceInfo | null): DeviceModel | null {
  return resolveDeviceModelFromRecord(device);
}
