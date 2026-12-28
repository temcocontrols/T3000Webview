/**
 * Graphic Refresh API
 *
 * Wraps existing graphic data operations.
 * Graphics use different FFI actions (Action 0, 1, etc.) not Action 17.
 *
 * NOTE: Graphics are handled differently from point data:
 * - Action 0: GET_PANEL_DATA
 * - Action 1: GET_INITIAL_DATA
 * - Action 2: SAVE_GRAPHIC_DATA
 *
 * This service provides database operations only until graphic refresh
 * is integrated with the unified service pattern.
 */

import { T3Database } from '../../../../lib/t3-database';
import type { Graphic } from '../../../../lib/t3-database/types/graphics.types';
import { API_BASE_URL } from '../../../config/constants';

/**
 * Graphic Refresh API
 *
 * Database operations for graphics
 * TODO: Integrate with Action 0/1 for device refresh
 */
export class GraphicRefreshApi {

  // ============================================
  // DATABASE LOAD (Cached data, no device communication)
  // ============================================

  /**
   * Load all graphics from database (cached data)
   *
   * Does NOT communicate with device - returns last saved data
   *
   * @param serialNumber - Device serial number
   * @returns Array of graphics from database
   */
  static async loadAllFromDB(serialNumber: number): Promise<Graphic[]> {
    const db = new T3Database(`${API_BASE_URL}/api`);
    return db.graphics.getAll(serialNumber);
  }

  /**
   * Load single graphic from database by index
   *
   * Does NOT communicate with device - returns last saved data
   *
   * @param serialNumber - Device serial number
   * @param index - Graphic index
   * @returns Graphic if found, undefined otherwise
   */
  static async loadFromDB(serialNumber: number, index: number): Promise<Graphic | undefined> {
    const db = new T3Database(`${API_BASE_URL}/api`);
    const graphics = await db.graphics.getAll(serialNumber);
    return graphics.find(graphic => graphic.index === index);
  }

  /**
   * Load single graphic from database by ID
   *
   * @param id - Graphic database ID
   * @returns Graphic if found, undefined otherwise
   */
  static async loadByIdFromDB(id: string): Promise<Graphic | undefined> {
    // Parse the id to get serialNumber and graphicId
    const [serialNumberStr, graphicIdStr] = id.split('-');
    const serialNumber = parseInt(serialNumberStr);
    const graphicId = parseInt(graphicIdStr);

    if (isNaN(serialNumber) || isNaN(graphicId)) {
      return undefined;
    }

    const db = new T3Database(`${API_BASE_URL}/api`);
    return await db.graphics.get(serialNumber, graphicId) || undefined;
  }

  // Device refreshes go through PanelDataRefreshService (Action 17, EntryType.GROUP = BAC_GRP);
  // the two "refreshFromDevice" stubs that used to live here never worked and are gone.

  /**
   * Write the editable cell(s) of one graphic (Action 16, entryType BAC_GRP = 10).
   *
   * The desktop writes these with WRITESCREEN_T3000 from the screen grid (BacnetScreen.cpp,
   * SCREEN_DESCRIPTION / SCREEN_LABEL); the C++ side takes the cached Control_group_point, applies
   * only the fields sent and writes the whole record, so only what changed has to travel.
   */
  static async updateGraphic(
    serialNumber: number,
    panelId: number,
    entryIndex: number,
    patch: { description?: string; label?: string; count?: number }
  ): Promise<void> {
    const response = await fetch(`${API_BASE_URL}/api/t3000/ffi/call`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        action: 16, // UPDATE_WEBVIEW_LIST
        msgId: `graphic-write-${Date.now()}`,
        from: 'react_graphics',
        panelId,
        serialNumber,
        entryType: 10, // BAC_GRP
        entryIndex,
        ...patch,
      }),
    });

    if (!response.ok) {
      throw new Error(`The device call failed (${response.status} ${response.statusText})`);
    }

    const json = await response.json();
    if (typeof json?.error === 'string' && json.error !== '') {
      throw new Error(json.error);
    }
    if (json?.data?.status !== true) {
      throw new Error('The device did not confirm the write.');
    }
  }
}
