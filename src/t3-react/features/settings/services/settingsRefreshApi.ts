/**
 * Settings Refresh API
 *
 * Handles reading device settings using GET_WEBVIEW_LIST (Action 17)
 * with READ_SETTING_COMMAND entry type.
 *
 * Architecture:
 * - Uses T3Transport FFI to call GET_WEBVIEW_LIST
 * - Reads Str_Setting_Info structure (400 bytes)
 * - Parses settings data into typed JavaScript objects
 * - Saves to database for offline access
 */

import { T3Transport } from '../../../../lib/t3-transport/core/T3Transport';
import { API_BASE_URL } from '../../../config/constants';
import LogUtil from '../../../../lib/t3-hvac/Util/LogUtil';
import { getMiniTypeDisplayName } from '../../../shared/services/deviceModel';

/**
 * How long one settings read may take.
 *
 * The FFI bridge serialises every call behind one lock and the background sync service uses
 * the same lock, so a read that lands behind a sync cycle (or behind a panel that has to be
 * timed out on the bus) takes longer than the transport's 10 s default - a 10 s limit just cut
 * the answer off and reported a timeout for a read that was still on its way.
 */
const SETTINGS_READ_TIMEOUT_MS = 30000;

/** A transport timeout is not an error the user should have to decode. */
function describeReadFailure(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  if (/timeout of \d+ms exceeded|ECONNABORTED/i.test(text)) {
    return `the read timed out after ${Math.round(SETTINGS_READ_TIMEOUT_MS / 1000)} s - T3000 was busy with another device read`;
  }
  return text;
}

/**
 * Settings data structure matching C++ Str_Setting_Info EXACTLY
 * Based on T3000-Source/T3000/CM5/ud_str.h lines 825-918
 *
 * IMPORTANT: Fields are in EXACT same order as C++ structure
 */
export interface DeviceSettings {
  // Bytes 0-17: Network Configuration
  ip_addr: string;                    // uint8_t[4]  - offset 0-3
  subnet: string;                     // uint8_t[4]  - offset 4-7
  gate_addr: string;                  // uint8_t[4]  - offset 8-11
  mac_addr: string;                   // uint8_t[6]  - offset 12-17

  // Bytes 18-20: Device Type
  tcp_type: number;                   // uint8_t     - offset 18 (0=STATIC, 1=DHCP)
  mini_type: number;                  // uint8_t     - offset 19
  debug: number;                      // uint8_t     - offset 20

  // Bytes 21-37: Protocol Info (Str_Pro_Info - 17 bytes)
  harware_rev: number;                // offset 21
  firmware0_rev_main: number;         // offset 22
  firmware0_rev_sub: number;          // offset 23
  frimware1_rev: number;              // offset 24 (PIC)
  frimware2_rev: number;              // offset 25 (C8051)
  frimware3_rev: number;              // offset 26 (SM5964)
  bootloader_rev: number;             // offset 27
  // ... rest of pro_info (28-37)

  // Bytes 38-46: COM Port Configuration
  com0_config: number;                // uint8_t     - offset 38
  com1_config: number;                // uint8_t     - offset 39
  com2_config: number;                // uint8_t     - offset 40
  refresh_flash_timer: number;        // uint8_t     - offset 41
  en_plug_n_play: number;             // uint8_t     - offset 42
  reset_default: number;              // uint8_t     - offset 43 (write 88=reset, 77=identify)
  com_baudrate0: number;              // uint8_t     - offset 44
  com_baudrate1: number;              // uint8_t     - offset 45
  com_baudrate2: number;              // uint8_t     - offset 46

  // Bytes 47-51: User Settings
  user_name: number;                  // uint8_t     - offset 47 (0=no, 1=disable, 2=enable)
  custmer_unite: number;              // uint8_t     - offset 48 (0=no)
  usb_mode: number;                   // uint8_t     - offset 49 (0=device, 1=host)
  network_number: number;             // uint8_t     - offset 50
  panel_type: number;                 // uint8_t     - offset 51

  // Bytes 52-71: Panel Name
  panel_name: string;                 // char[20]    - offset 52-71

  // Bytes 72-73: Panel Configuration
  en_panel_name: number;              // uint8_t     - offset 72
  panel_number: number;               // uint8_t     - offset 73

  // Bytes 74-173: DynDNS Configuration
  dyndns_user: string;                // char[32]    - offset 74-105
  dyndns_pass: string;                // char[32]    - offset 106-137
  dyndns_domain: string;              // char[32]    - offset 138-169
  en_dyndns: number;                  // uint8_t     - offset 170 (0=no, 1=disable, 2=enable)
  dyndns_provider: number;            // uint8_t     - offset 171 (0=3322.org, 1=dyndns.com, 2=no-ip.com)
  dyndns_update_time: number;         // uint16_t    - offset 172-173 (minutes)

  // Bytes 174-190: Time Configuration
  en_sntp: number;                    // uint8_t     - offset 174 (0=no, 1=disable)
  time_zone: number;                  // signed short - offset 175-176
  n_serial_number: number;            // unsigned int - offset 177-180
  // update_dyndns: UN_Time (10 bytes) - offset 181-190

  // Bytes 191-236: Advanced Settings
  mstp_network_number: number;        // uint16_t    - offset 191-192
  BBMD_EN: number;                    // uint8_t     - offset 193
  sd_exist: number;                   // uint8_t     - offset 194 (1=no, 2=yes, 3=format error)
  modbus_port: number;                // unsigned short - offset 195-196
  modbus_id: number;                  // unsigned char - offset 197
  object_instance: number;            // unsigned int - offset 198-201
  time_update_since_1970: number;     // unsigned int - offset 202-205
  time_zone_summer_daytime: number;   // unsigned char - offset 206
  sntp_server: string;                // char[30]    - offset 207-236

  // Bytes 237-252: Device Capabilities
  zegbee_exsit: number;               // unsigned char - offset 237
  LCD_Display: number;                // unsigned char - offset 238 (1=always on, 0=off)
  flag_time_sync_pc: number;          // unsigned char - offset 239 (0=no need, 1=sync)
  time_sync_auto_manual: number;      // unsigned char - offset 240 (0=NTP server, 1=PC sync)
  sync_time_results: number;          // unsigned char - offset 241 (0=failed, 1=success)
  mstp_id: number;                    // unsigned char - offset 242
  zigbee_panid: number;               // unsigned short - offset 243-244
  max_master: number;                 // unsigned char - offset 245 (max 245)
  special_flag: number;               // unsigned char - offset 246 (bit0=PT1K, bit1=PT100)
  uart_parity: number[];              // unsigned char[3] - offset 247-249
  uart_stopbit: number[];             // unsigned char[3] - offset 250-252

  // Bytes 253-270: Display & System Settings
  // display_lcd: lcdconfig (7 bytes) - offset 253-259
  lcd_point_type: number;             // unsigned char - offset 253 (0=Output, 1=Input, 2=Variable)
  lcd_point_number: number;           // unsigned char - offset 254 (1-128)
  // lcd_mod_reg padding: bytes 255-259
  start_month: number;                // unsigned char - offset 260
  start_day: number;                  // unsigned char - offset 261
  end_month: number;                  // unsigned char - offset 262
  end_day: number;                    // unsigned char - offset 263
  network_number_hi: number;          // unsigned char - offset 264
  webview_json_flash: number;         // unsigned char - offset 265 (0=old, 2=new JSON)
  max_var: number;                    // unsigned char - offset 266 (ESP32 only, ST fixed 128)
  max_in: number;                     // unsigned char - offset 267 (ESP32 only, ST fixed 64)
  max_out: number;                    // unsigned char - offset 268 (ESP32 only, ST fixed 64)
  fix_com_config: number;             // unsigned char - offset 269 (0=auto, non-0=fixed)
  write_flash: number;                // unsigned char - offset 270 (minutes, 0=disabled)

  // Metadata (not from C++ structure)
  serialNumber: number;               // For compatibility
  lastUpdated: string;                // ISO timestamp
  MiniTypeName?: string;              // Friendly name for mini_type (computed field)
}

export interface RefreshResult {
  success: boolean;
  message: string;
  data?: DeviceSettings;
  timestamp: string;
}

/**
 * Settings Refresh API
 */
export class SettingsRefreshApi {

  /** Last raw 400-byte array received from C++ — used for SEND vs RECV comparison */
  static _lastReceivedRaw: number[] = [];

  /**
   * Per-device cache of the last Str_Setting_Info read, stored through the generic
   * config API (APPLICATION_CONFIG, device_serial scoped). Settings are not in any
   * of the device tables, so this is what lets the page show the last known values
   * when a panel does not answer.
   */
  private static readonly CACHE_KEY = 'device.settings.raw';
  private static readonly CONFIG_ENDPOINT = `${API_BASE_URL}/api/config`;

  /**
   * Refresh device settings from device using GET_WEBVIEW_LIST (Action 17)
   *
   * Uses READ_SETTING_COMMAND to read Str_Setting_Info structure (400 bytes)
   * from device and parse into typed JavaScript object
   *
   * @param serialNumber - Device serial number
   * @param target - Optional panelId/objectInstance from the device record; when
   *                 supplied the call does not depend on the UDP panel list
   *                 (action 4), which is empty on an RS485 install.
   * @returns Refresh result with parsed settings data
   */
  static async refreshFromDevice(
    serialNumber: number,
    target?: { panelId?: number; objectInstance?: number }
  ): Promise<RefreshResult> {
    const timestamp = new Date().toISOString();

    try {
      LogUtil.Debug(`[SettingsRefreshApi] Refreshing settings for device ${serialNumber}`);

      // Call Action 17: GET_WEBVIEW_LIST with READ_SETTING_COMMAND (entryType = 98)
      // Returns single Str_Setting_Info structure (400 bytes).
      const transport = new T3Transport({
        apiBaseUrl: `${API_BASE_URL}/api`,
        timeout: SETTINGS_READ_TIMEOUT_MS,
      });
      await transport.connect('ffi');
      let resp: any;
      try {
        const resolved =
          target?.panelId && target?.objectInstance
            ? { panelId: target.panelId, objectInstance: target.objectInstance }
            : undefined;
        resp = await transport.getDeviceSettings(serialNumber, resolved);
      } finally {
        await transport.disconnect();
      }
      LogUtil.Debug('[SettingsRefreshApi] Raw response:', JSON.stringify(resp).substring(0, 500));

      // Validate the response really carries the 400-byte array — the C++ side can
      // return an empty device_data / missing `All` on a timeout, which would
      // otherwise parse as all-zeros and blank every field.
      if (!resp || resp.success === false) {
        throw new Error(resp?.error || resp?.data?.error || 'Device returned error response');
      }
      if (!resp.data) {
        throw new Error('No data received from device');
      }
      const deviceData =
        (resp.data as any)?.data?.device_data?.[0] ||
        (resp.data as any)?.device_data?.[0];
      if (!deviceData) {
        // C++ answers with only the request echo when the blocking read times out.
        throw new Error('The device did not answer the settings read — panel offline or busy');
      }
      const all: number[] = deviceData.All || [];
      if (all.length < 400) {
        throw new Error(
          `Settings read returned an empty/invalid array (${all.length} bytes) — device may be busy or offline`
        );
      }

      // Parse response data
      const settings = this.parseSettingsData(resp.data, serialNumber, timestamp);

      // Cache the raw block so the page still has values when the panel is offline
      await this.saveToDatabase(settings, serialNumber);

      return {
        success: true,
        message: 'Settings refreshed successfully',
        data: settings,
        timestamp,
      };

    } catch (error) {
      // The page layer (fetchSettings / handleRefresh) shows the message in the
      // error banner and logs it once — keep this service quiet to avoid spam.
      LogUtil.Debug(`[SettingsRefreshApi] Refresh failed:`, error);
      return {
        success: false,
        message: `Failed to refresh settings: ${describeReadFailure(error)}`,
        timestamp,
      };
    }
  }

  /**
   * Load settings from the per-device cache (last successful device read)
   *
   * @param serialNumber - Device serial number
   * @returns Settings data or undefined if this device was never read
   */
  static async loadFromDB(serialNumber: number): Promise<DeviceSettings | undefined> {
    try {
      const response = await fetch(
        `${this.CONFIG_ENDPOINT}/${this.CACHE_KEY}?device_serial=${serialNumber}`
      );
      if (!response.ok) return undefined;

      const row = await response.json();
      if (!row || typeof row.config_value !== 'string') return undefined;

      const all = JSON.parse(row.config_value);
      if (!Array.isArray(all) || all.length < 400) return undefined;

      const timestamp = row.updated_at ? String(row.updated_at) : new Date().toISOString();
      return this.parseSettingsData({ data: { device_data: [{ All: all }] } }, serialNumber, timestamp);
    } catch (error) {
      LogUtil.Warn('[SettingsRefreshApi] Failed to read cached settings:', error);
      return undefined;
    }
  }

  /**
   * Parse raw device data into DeviceSettings object
   *
   * Parses 400-byte Str_Setting_Info structure from device response
   * See SETTINGS_FIELD_MAPPING.md for complete byte offset documentation
   *
   * @param rawData - Raw response data from device containing 400-byte array
   * @param serialNumber - Device serial number
   * @param timestamp - Refresh timestamp
   * @returns Parsed settings object
   */
  private static parseSettingsData(rawData: any, serialNumber: number, timestamp: string): DeviceSettings {
    LogUtil.Debug('[SettingsRefreshApi] Parsing settings data:', JSON.stringify(rawData).substring(0, 300));

    // Extract the 400-byte array from response
    // Response structure: {data: {device_data: [{All: [...]}]}}
    const deviceData = rawData.data?.device_data?.[0] || rawData.device_data?.[0] || rawData;
    const all: number[] = deviceData.All || [];

    // Store for later SEND vs RECV byte comparison
    SettingsRefreshApi._lastReceivedRaw = [...all];
    LogUtil.Debug('[ByteCompare][RECV] Raw 400-byte array from C++:', [...all]);
    LogUtil.Debug('[ByteCompare][RECV] Length:', all.length);

    LogUtil.Debug(`[SettingsRefreshApi] Extracted array length: ${all.length}`);
    LogUtil.Debug(`[SettingsRefreshApi] First 20 bytes:`, all.slice(0, 20));
    LogUtil.Debug(`[SettingsRefreshApi] Bytes 150-180:`, all.slice(150, 180));

    // Search for value 111 (LCD_Display showing wrong value)
    for (let i = 0; i < all.length; i++) {
      if (all[i] === 111) {
        LogUtil.Debug(`[SettingsRefreshApi] Found byte 111 at offset ${i}`);
      }
    }

    // Search for value 1 (potential mstp_id or mstp_network)
    for (let i = 0; i < all.length; i++) {
      if (all[i] === 1) {
        LogUtil.Debug(`[SettingsRefreshApi] Found byte 1 at offset ${i}`);
      }
    }

    // Search for the pattern [104, 171, 3, 0] which is 240488 in little-endian
    for (let i = 0; i < all.length - 3; i++) {
      if (all[i] === 104 && all[i+1] === 171 && all[i+2] === 3 && all[i+3] === 0) {
        LogUtil.Debug(`[SettingsRefreshApi] Found pattern [104,171,3,0] at offset ${i}`);
      }
    }

    // Search for BIP Network value 65535 (0xFFFF) = [255, 255] in little-endian
    for (let i = 0; i < all.length - 1; i++) {
      if (all[i] === 255 && all[i+1] === 255) {
        LogUtil.Debug(`[SettingsRefreshApi] Found pattern [255,255] (65535) at offset ${i}`);
      }
    }

    // Search for Max Master value 254 (0xFE)
    for (let i = 0; i < all.length; i++) {
      if (all[i] === 254) {
        LogUtil.Debug(`[SettingsRefreshApi] Found byte 254 at offset ${i}`);
      }
    }

    // Search for Panel Number 144 (0x90)
    for (let i = 0; i < all.length; i++) {
      if (all[i] === 144) {
        LogUtil.Debug(`[SettingsRefreshApi] Found byte 144 at offset ${i}`);
      }
    }

    if (!all || all.length < 400) {
      // Dump the raw response so we can see the actual C++ response structure and fix the extraction path
      LogUtil.Warn('[ByteCompare][RECV] all[] is SHORT — full rawData structure:', JSON.stringify(rawData));
      LogUtil.Warn('[ByteCompare][RECV] rawData.data =', JSON.stringify(rawData?.data));
      LogUtil.Warn('[ByteCompare][RECV] rawData.data?.device_data =', JSON.stringify(rawData?.data?.device_data));
      LogUtil.Warn('[ByteCompare][RECV] rawData.All =', JSON.stringify(rawData?.All));
      
      // Never silently parse an empty/short array as all-zeros — every field would
      // come back blank/wrong. Fail loudly instead.
      throw new Error(
        `Invalid settings response: expected 400 bytes but got ${all?.length || 0}. ` +
        `The device may be busy, offline, or the FFI read failed.`
      );
    }

    // Helper functions for byte parsing with detailed logging
    const bytesToIP = (offset: number): string => {
      const b0 = all[offset]     ?? 0;
      const b1 = all[offset + 1] ?? 0;
      const b2 = all[offset + 2] ?? 0;
      const b3 = all[offset + 3] ?? 0;
      const result = `${b0}.${b1}.${b2}.${b3}`;
      LogUtil.Debug(`[Parse] IP [${offset}-${offset+3}]: [${b0}, ${b1}, ${b2}, ${b3}] → "${result}"`);
      return result;
    };

    const bytesToMAC = (offset: number): string => {
      const rawBytes = all.slice(offset, offset + 6);
      // Use per-element ?? 0 fallbacks (same pattern as bytesToIP) so an empty/short
      // array always yields a valid "00-00-00-00-00-00" string rather than ""
      const bytes = Array.from({ length: 6 }, (_, i) => rawBytes[i] ?? 0);
      const result = bytes.map(b => b.toString(16).padStart(2, '0').toUpperCase()).join('-');
      LogUtil.Debug(`[Parse] MAC [${offset}-${offset+5}]: [${bytes.join(', ')}] → "${result}"`);
      return result;
    };

    const bytesToString = (offset: number, length: number): string => {
      const bytes = all.slice(offset, offset + length);
      const nullIndex = bytes.indexOf(0);
      const validBytes = nullIndex >= 0 ? bytes.slice(0, nullIndex) : bytes;
      const result = String.fromCharCode(...validBytes);
      LogUtil.Debug(`[Parse] String [${offset}-${offset+length-1}]: [${bytes.slice(0, Math.min(10, bytes.length)).join(', ')}...] → "${result}" (stopped at null: ${nullIndex})`);
      return result;
    };

    const bytesToUint16 = (offset: number): number => {
      const result = all[offset] | (all[offset + 1] << 8);
      LogUtil.Debug(`[Parse] Uint16 [${offset}-${offset+1}]: [${all[offset]}, ${all[offset+1]}] → ${result} (little-endian)`);
      return result;
    };

    const bytesToUint32 = (offset: number): number => {
      const result = all[offset] | (all[offset + 1] << 8) | (all[offset + 2] << 16) | (all[offset + 3] << 24);
      LogUtil.Debug(`[Parse] Uint32 [${offset}-${offset+3}]: [${all[offset]}, ${all[offset+1]}, ${all[offset+2]}, ${all[offset+3]}] → ${result} (little-endian)`);
      return result;
    };

    const bytesToInt16 = (offset: number): number => {
      const value = all[offset] | (all[offset + 1] << 8);
      const result = value > 32767 ? value - 65536 : value;
      LogUtil.Debug(`[Parse] Int16 [${offset}-${offset+1}]: [${all[offset]}, ${all[offset+1]}] → ${result} (signed)`);
      return result;
    };

    // Device name for mini_type — one shared table (deviceModel.ts mirrors Getminitypename).
    const getMiniTypeName = getMiniTypeDisplayName;

    // Parse all fields according to C++ structure (see SETTINGS_FIELD_MAPPING.md)
    LogUtil.Info(`[Parse] ========== Starting 400-byte Settings Parsing ==========`);
    LogUtil.Info(`[Parse] Raw array full 400 bytes: [${all.join(',')}], for easy copy and compare`);
    LogUtil.Info(`[Parse] BYTE POSITION MAP:`);
    LogUtil.Info(`  [0-3]   = IP Address (4 bytes)`);
    LogUtil.Info(`  [4-7]   = Subnet Mask (4 bytes)`);
    LogUtil.Info(`  [8-11]  = Gateway (4 bytes)`);
    LogUtil.Info(`  [12-17] = MAC Address (6 bytes)`);
    LogUtil.Info(`  [18]    = TCP Type (1 byte: 0=STATIC, 1=DHCP)`);
    LogUtil.Info(`  [19]    = Mini Type / Device Type (1 byte: PRODUCT_* enum — 1=T3-BB, 2=T3-LB, 3=T3-TB, …)`);
    LogUtil.Info(`  [20]    = Panel Type (1 byte)`);
    LogUtil.Info(`  [21-37] = Str_Pro_Info (17 bytes: HW version, firmware versions)`);
    LogUtil.Info(`  [52-71] = Panel Name (20 bytes string)`);
    LogUtil.Info(`  [73]    = Panel Number (1 byte)`);
    LogUtil.Info(`  [170]   = Modbus RTU ID (1 byte)`);
    LogUtil.Info(`  [177-180] = Object Instance (4 bytes little-endian)`);
    LogUtil.Info(`  [198-201] = Serial Number (4 bytes little-endian)`);
    LogUtil.Info(`  [207-236] = SNTP Server (30 bytes string)`);
    LogUtil.Info(`  [237]   = Zigbee Exist (1 byte)`);
    LogUtil.Info(`  [238]   = LCD Display Mode (1 byte: 0=Always Off, 1-254=Delay secs, 255=Always On)`);
    LogUtil.Info(`  [242]   = MSTP ID (1 byte)`);
    LogUtil.Info(`  [245]   = Max Master (1 byte)`);
    LogUtil.Info(`────────────────────────────────────────────────────`);

    const parsed = {
      // Network Settings (bytes 0-18)
      ip_addr: bytesToIP(0),                          // offset 0-3
      subnet: bytesToIP(4),                            // offset 4-7
      gate_addr: bytesToIP(8),                         // offset 8-11
      mac_addr: bytesToMAC(12),                        // offset 12-17
      tcp_type: (() => {
        const value = all[18] ?? 0;
        LogUtil.Debug(`[Parse] TCP Type [18]: ${value} → ${value === 0 ? 'STATIC' : 'DHCP'}`);
        return value;
      })(),

      // Device Info
      mini_type: (() => {
        const rawValue = all[19] ?? 0;
        const mcuType = (rawValue & 0xC0) >>> 6; // Upper 2 bits — logging only, the firmware uses the raw byte
        const mcuNames = ['', '(GD)', '(APM)', ''];
        LogUtil.Info(`[Parse] Mini Type [19]: rawByte=${rawValue} → ${getMiniTypeDisplayName(rawValue)} (MCU=${mcuType} ${mcuNames[mcuType]})`);
        LogUtil.Info(`  ✓ Byte[19]=${all[19]} is mini_type = ${getMiniTypeDisplayName(rawValue)}`);
        return rawValue;
      })(),
      panel_type: all[51] ?? 0,                        // offset 51
      panel_name: bytesToString(52, 20),               // offset 52-71
      en_panel_name: all[72] ?? 0,                     // offset 72
      panel_number: all[73] ?? 0,                      // offset 73
      object_instance: bytesToUint32(198),             // offset 198-201 (CORRECTED!)

      // Communication Settings
      com0_config: all[38] ?? 0,                       // offset 38
      com1_config: all[39] ?? 0,                       // offset 39
      com2_config: all[40] ?? 0,                       // offset 40
      refresh_flash_timer: all[41] ?? 0,               // offset 41
      en_plug_n_play: all[42] ?? 0,                    // offset 42
      reset_default: all[43] ?? 0,                     // offset 43 (write 88=reset, 77=identify)
      com_baudrate0: all[44] ?? 0,                     // offset 44
      com_baudrate1: all[45] ?? 0,                     // offset 45
      com_baudrate2: all[46] ?? 0,                     // offset 46

      // User Settings
      user_name: all[47] ?? 0,                         // offset 47
      custmer_unite: all[48] ?? 0,                     // offset 48
      usb_mode: all[49] ?? 0,                          // offset 49
      network_number: all[50] ?? 0,                    // offset 50

      uart_parity: [all[247] ?? 0, all[248] ?? 0, all[249] ?? 0],    // offset 247-249
      uart_stopbit: [all[250] ?? 0, all[251] ?? 0, all[252] ?? 0],   // offset 250-252

      // Protocol Settings
      network_number_hi: all[264] ?? 0,                // offset 264
      BBMD_EN: all[193] ?? 0,                          // offset 193
      sd_exist: all[194] ?? 0,                         // offset 194
      modbus_port: bytesToUint16(195),                 // offset 195-196
      modbus_id: all[197] ?? 1,                        // offset 197
      mstp_id: all[242] ?? 0,                          // offset 242
      zigbee_panid: bytesToUint16(243),                // offset 243-244
      max_master: all[245] ?? 127,                     // offset 245

      // Time Settings
      en_sntp: all[174] ?? 0,                          // offset 174
      time_zone: bytesToInt16(175),                    // offset 175-176
      n_serial_number: bytesToUint32(177),             // offset 177-180
      // update_dyndns (UN_Time): offsets 181-190 (10 bytes, not parsed individually)
      mstp_network_number: bytesToUint16(191),         // offset 191-192
      time_update_since_1970: bytesToUint32(202),      // offset 202-205
      time_zone_summer_daytime: all[206] ?? 0,         // offset 206
      sntp_server: bytesToString(207, 30),             // offset 207-236
      time_sync_auto_manual: all[240] ?? 0,            // offset 240
      start_month: all[260] ?? 0,                      // offset 260
      start_day: all[261] ?? 0,                        // offset 261
      end_month: all[262] ?? 0,                        // offset 262
      end_day: all[263] ?? 0,                          // offset 263

      // DynDNS Settings
      dyndns_user: bytesToString(74, 32),              // offset 74-105 (32 bytes)
      dyndns_pass: bytesToString(106, 32),             // offset 106-137 (32 bytes)
      dyndns_domain: bytesToString(138, 32),           // offset 138-169 (32 bytes)
      en_dyndns: all[170] ?? 0,                        // offset 170
      dyndns_provider: all[171] ?? 0,                  // offset 171
      dyndns_update_time: bytesToUint16(172),          // offset 172-173

      // Hardware/Features
      debug: all[20] ?? 0,                             // offset 20
      harware_rev: all[21] ?? 0,                       // offset 21
      firmware0_rev_main: all[22] ?? 0,                // offset 22
      firmware0_rev_sub: all[23] ?? 0,                 // offset 23
      frimware1_rev: all[24] ?? 0,                     // offset 24 (PIC)
      frimware2_rev: all[25] ?? 0,                     // offset 25 (C8051)
      frimware3_rev: all[26] ?? 0,                     // offset 26 (SM5964)
      bootloader_rev: all[27] ?? 0,                    // offset 27
      zegbee_exsit: all[237] ?? 0,                     // offset 237
      LCD_Display: all[238] ?? 0,                      // offset 238
      flag_time_sync_pc: all[239] ?? 0,                // offset 239
      sync_time_results: all[241] ?? 0,                // offset 241
      special_flag: all[246] ?? 0,                     // offset 246

      // LCD Display Configuration
      lcd_point_type: all[253] ?? 0,                   // offset 253 (0=Output, 1=Input, 2=Variable)
      lcd_point_number: all[254] ?? 1,                 // offset 254 (1-128)

      // System Settings
      webview_json_flash: all[265] ?? 0,               // offset 265
      max_var: all[266] ?? 0,                          // offset 266
      max_in: all[267] ?? 0,                           // offset 267
      max_out: all[268] ?? 0,                          // offset 268
      fix_com_config: all[269] ?? 0,                   // offset 269
      write_flash: all[270] ?? 0,                      // offset 270

      // Metadata
      serialNumber,
      lastUpdated: timestamp,
      MiniTypeName: getMiniTypeName(all[19] ?? 0),  // Computed friendly name
    };

    // Summary log showing key transformations
    LogUtil.Info('=== Settings Parsing Summary ===');
    LogUtil.Info(`Network: IP=${parsed.ip_addr}, MAC=${parsed.mac_addr}`);
    LogUtil.Info(`Device: "${parsed.panel_name}" (Panel#${parsed.panel_number})`);
    LogUtil.Info(`Module: ${getMiniTypeName(parsed.mini_type)} (raw=${parsed.mini_type}, MCU=${((parsed.mini_type & 0xC0) >>> 0).toString(16).toUpperCase()})`);
    LogUtil.Info(`IDs: Object Instance=${parsed.object_instance}, Serial=${parsed.n_serial_number}`);
    LogUtil.Info(`Protocol: Modbus=${parsed.modbus_id}, MSTP=${parsed.mstp_id}, MSTP Net=${parsed.mstp_network_number}, BIP Net=${parsed.network_number}, Max Master=${parsed.max_master}`);
    LogUtil.Info(`LCD: mode=${parsed.LCD_Display} (0=Always Off, 1-254=Delay secs, 255=Always On; old fw<5.19: 1=Always On)`);
    LogUtil.Info('================================');

    LogUtil.Debug('[SettingsRefreshApi] Parsed settings:', {
      ip_addr: parsed.ip_addr,
      subnet: parsed.subnet,
      gate_addr: parsed.gate_addr,
      mac_addr: parsed.mac_addr,
      panel_name: parsed.panel_name,
      object_instance: parsed.object_instance,
    });

    return parsed;
  }

  /**
   * Serialize DeviceSettings object into 400-byte array for device update
   *
   * Converts typed fields back to raw bytes matching C++ Str_Setting_Info structure
   * See SETTINGS_FIELD_MAPPING.md for complete byte offset documentation
   *
   * @param settings - Settings object to serialize
   * @returns 400-byte array ready for device update
   */
  static serializeSettingsData(settings: DeviceSettings): number[] {
    // Seed with the last received raw bytes so that bytes not explicitly serialised
    // (e.g. Str_Pro_Info remainder bytes 28-37, update_dyndns bytes 181-190,
    //  lcd_mod_reg padding bytes 255-259, and bytes 271-399) keep their original
    // device values instead of being overwritten with 0.
    const base = SettingsRefreshApi._lastReceivedRaw;
    const all: number[] = base.length === 400
      ? [...base]
      : new Array(400).fill(0);

    // Helper functions for byte serialization
    const ipToBytes = (ip: string, offset: number) => {
      const parts = ip.split('.').map(Number);
      for (let i = 0; i < 4; i++) {
        all[offset + i] = parts[i] || 0;
      }
    };

    const macToBytes = (mac: string, offset: number) => {
      const parts = mac.split(/[:\-]/).map(hex => parseInt(hex, 16));
      for (let i = 0; i < 6; i++) {
        all[offset + i] = parts[i] || 0;
      }
    };

    const stringToBytes = (str: string, offset: number, maxLen: number) => {
      // Write the string content
      const writeLen = Math.min(str.length, maxLen);
      for (let i = 0; i < writeLen; i++) {
        all[offset + i] = str.charCodeAt(i);
      }
      // Write null terminator if there is room — bytes beyond the null are left
      // as the seeded value (device's original bytes) so padding like 0xFF is preserved.
      if (writeLen < maxLen) {
        all[offset + writeLen] = 0;
      }
    };

    const uint16ToBytes = (value: number, offset: number) => {
      all[offset] = value & 0xFF;
      all[offset + 1] = (value >> 8) & 0xFF;
    };

    const uint32ToBytes = (value: number, offset: number) => {
      all[offset] = value & 0xFF;
      all[offset + 1] = (value >> 8) & 0xFF;
      all[offset + 2] = (value >> 16) & 0xFF;
      all[offset + 3] = (value >> 24) & 0xFF;
    };

    const int16ToBytes = (value: number, offset: number) => {
      const unsigned = value < 0 ? value + 65536 : value;
      all[offset] = unsigned & 0xFF;
      all[offset + 1] = (unsigned >> 8) & 0xFF;
    };

    // Serialize all fields matching C++ structure exactly

    // Network Settings (bytes 0-18)
    ipToBytes(settings.ip_addr, 0);
    ipToBytes(settings.subnet, 4);
    ipToBytes(settings.gate_addr, 8);
    macToBytes(settings.mac_addr, 12);
    all[18] = settings.tcp_type;

    // Device Type (bytes 19-20)
    all[19] = settings.mini_type;
    all[20] = settings.debug;

    // Protocol Info (bytes 21-27)
    all[21] = settings.harware_rev;
    all[22] = settings.firmware0_rev_main;
    all[23] = settings.firmware0_rev_sub;
    all[24] = settings.frimware1_rev;
    all[25] = settings.frimware2_rev;
    all[26] = settings.frimware3_rev;
    all[27] = settings.bootloader_rev;

    // COM Port Configuration (bytes 38-46)
    all[38] = settings.com0_config;
    all[39] = settings.com1_config;
    all[40] = settings.com2_config;
    all[41] = settings.refresh_flash_timer;
    all[42] = settings.en_plug_n_play;
    all[43] = settings.reset_default;
    all[44] = settings.com_baudrate0;
    all[45] = settings.com_baudrate1;
    all[46] = settings.com_baudrate2;

    // User Settings (bytes 47-51)
    all[47] = settings.user_name;
    all[48] = settings.custmer_unite;
    all[49] = settings.usb_mode;
    all[50] = settings.network_number;
    all[51] = settings.panel_type;

    // Panel Name (bytes 52-71)
    stringToBytes(settings.panel_name, 52, 20);

    // Panel Configuration (bytes 72-73)
    all[72] = settings.en_panel_name;
    all[73] = settings.panel_number;

    // DynDNS Configuration (bytes 74-173)
    stringToBytes(settings.dyndns_user, 74, 32);
    stringToBytes(settings.dyndns_pass, 106, 32);
    stringToBytes(settings.dyndns_domain, 138, 32);
    all[170] = settings.en_dyndns;
    all[171] = settings.dyndns_provider;
    uint16ToBytes(settings.dyndns_update_time, 172);

    // Time Configuration (bytes 174-190)
    all[174] = settings.en_sntp;
    int16ToBytes(settings.time_zone, 175);
    uint32ToBytes(settings.n_serial_number, 177);
    // update_dyndns (UN_Time): 181-190 (10 bytes, not serialized individually)

    // Advanced Settings (bytes 191-236)
    uint16ToBytes(settings.mstp_network_number, 191);
    all[193] = settings.BBMD_EN;
    all[194] = settings.sd_exist;
    uint16ToBytes(settings.modbus_port, 195);
    all[197] = settings.modbus_id;
    uint32ToBytes(settings.object_instance, 198);
    uint32ToBytes(settings.time_update_since_1970, 202);
    all[206] = settings.time_zone_summer_daytime;
    stringToBytes(settings.sntp_server, 207, 30);

    // Device Capabilities (bytes 237-252)
    all[237] = settings.zegbee_exsit;
    all[238] = settings.LCD_Display;
    all[239] = settings.flag_time_sync_pc;
    all[240] = settings.time_sync_auto_manual;
    all[241] = settings.sync_time_results;
    all[242] = settings.mstp_id;
    uint16ToBytes(settings.zigbee_panid, 243);
    all[245] = settings.max_master;
    all[246] = settings.special_flag;
    all[247] = settings.uart_parity[0];
    all[248] = settings.uart_parity[1];
    all[249] = settings.uart_parity[2];
    all[250] = settings.uart_stopbit[0];
    all[251] = settings.uart_stopbit[1];
    all[252] = settings.uart_stopbit[2];

    // Display & System Settings (bytes 253-270)
    all[253] = settings.lcd_point_type;                // LCD point type (0=Output, 1=Input, 2=Variable)
    all[254] = settings.lcd_point_number;              // LCD point number (1-128)
    // lcd_mod_reg padding: 255-259 (leave as 0)
    all[260] = settings.start_month;
    all[261] = settings.start_day;
    all[262] = settings.end_month;
    all[263] = settings.end_day;
    all[264] = settings.network_number_hi;
    all[265] = settings.webview_json_flash;
    all[266] = settings.max_var;
    all[267] = settings.max_in;
    all[268] = settings.max_out;
    all[269] = settings.fix_com_config;
    all[270] = settings.write_flash;

    LogUtil.Info(`[Parse] ========== Starting 400-byte Settings Serialization (SAVE to C++) ==========`);
    LogUtil.Info(`[Parse] Raw array full 400 bytes: [${all.join(',')}], for easy copy and compare`);
    LogUtil.Info(`[Parse] Full 400-byte array: [${all.join(',')}]`);
    LogUtil.Info(`[Parse] Key fields being sent:`);
    LogUtil.Info(`  [0-3]   IP Address     : ${settings.ip_addr}`);
    LogUtil.Info(`  [4-7]   Subnet Mask    : ${settings.subnet}`);
    LogUtil.Info(`  [8-11]  Gateway        : ${settings.gate_addr}`);
    LogUtil.Info(`  [12-17] MAC Address    : ${settings.mac_addr}`);
    LogUtil.Info(`  [52-71] Panel Name     : "${settings.panel_name}"`);
    LogUtil.Info(`  [73]    Panel Number   : ${settings.panel_number}`);
    LogUtil.Info(`  [177-180] Serial Number  : ${settings.n_serial_number}`);
    LogUtil.Info(`  [198-201] Object Instance: ${settings.object_instance}`);
    LogUtil.Info(`  [238]   LCD Display    : ${settings.LCD_Display}`);
    LogUtil.Info(`  [242]   MSTP ID        : ${settings.mstp_id}`);
    LogUtil.Info(`  [245]   Max Master     : ${settings.max_master}`);
    LogUtil.Info(`[Parse] ========== End Serialization ==========`);

    // ── RECV vs SEND byte diff ─────────────────────────────────────────────
    const recv = SettingsRefreshApi._lastReceivedRaw;
    if (recv.length === 400) {
      const diffs: string[] = [];
      for (let i = 0; i < 400; i++) {
        if (recv[i] !== all[i]) {
          diffs.push(`  [${i}] RECV=${recv[i]} → SEND=${all[i]}`);
        }
      }
      if (diffs.length === 0) {
        LogUtil.Info('%c[ByteCompare][DIFF] PERFECT MATCH — SEND is identical to RECV (400 bytes)', 'background:#52c41a;color:#fff;font-weight:bold;padding:2px 6px');
      } else {
        LogUtil.Info(`%c[ByteCompare][DIFF] ${diffs.length} byte(s) differ between RECV and SEND:`, 'background:#fa8c16;color:#fff;font-weight:bold;padding:2px 6px');
        diffs.forEach(d => LogUtil.Info(d));
      }
    } else {
      LogUtil.Info('[ByteCompare][DIFF] Cannot compare — no RECV data stored (length:', recv.length, ')');
    }

    return all;
  }

  /**
   * Save settings to database
   *
   * Upserts into NETWORK_SETTINGS table
   *
   * @param settings - Settings data to save
   */
  private static async saveToDatabase(settings: DeviceSettings, serialNumber: number): Promise<void> {
    try {
      const raw = SettingsRefreshApi._lastReceivedRaw;
      if (!raw || raw.length < 400) return;

      const response = await fetch(this.CONFIG_ENDPOINT, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          key: this.CACHE_KEY,
          value: JSON.stringify(raw),
          config_type: 'json',
          device_serial: String(serialNumber),
        }),
      });
      if (!response.ok) {
        LogUtil.Warn(`[SettingsRefreshApi] Settings cache write failed (HTTP ${response.status}) for device ${serialNumber}`);
        return;
      }
      LogUtil.Debug(`[SettingsRefreshApi] Cached settings for device ${serialNumber} (${settings.n_serial_number})`);
    } catch (error) {
      // Caching is best-effort — never fail a successful device read because of it.
      LogUtil.Warn('[SettingsRefreshApi] Failed to cache settings:', error);
    }
  }
}
