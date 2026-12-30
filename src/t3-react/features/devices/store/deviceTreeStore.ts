/**
 * Device Tree Zustand Store
 *
 * Manages all device tree state and operations
 * Maps to C++ m_product vector and CMainFrame methods
 *
 * C++ Reference:
 * - m_product vector devices array
 * - product_register_value deviceStatuses map
 * - m_refresh_net_label needsRefresh flag
 * - m_pFreshTree thread startSync() / stopSync()
 * - m_pCheck_net_device_online startStatusMonitor()
 *
 * See LEFT_PANEL_CPP_DESIGN.md Section 2 & 3 for threading patterns
 */

import { create } from 'zustand';
import { devtools } from 'zustand/middleware';
import type {
  DeviceInfo,
  TreeNode,
  BuildingInfo,
  ScanOptions,
  DeviceStatus,
  DevicesResponse,
} from '../../../shared/types/device';
import DeviceApiService from '../../../services/deviceApi';
import { buildTreeFromDevices, buildFlatDeviceNodes } from '../lib/treeBuilder';
import { useStatusBarStore } from '../../../store/statusBarStore';
import { API_BASE_URL } from '../../../config/constants';
import { T3Transport } from '../../../../lib/t3-transport/core/T3Transport';
import { T3Database } from '../../../../lib/t3-database';
import PanelDataRefreshService from '../../../shared/services/panelDataRefreshService';
import LogUtil from '@hvac/Util/LogUtil';
import { brandNow } from '../../../shared/hooks/useBrandText';

/**
 * Clean device name: remove null bytes and garbage characters from C++ buffers
 */
const cleanDeviceName = (name: string | undefined | null, fallback: string = 'Unknown'): string => {
  if (!name) return fallback;
  // Remove null bytes and everything after, then trim
  const cleaned = name.split('\0')[0].trim();
  return cleaned || fallback;
};

// A sub-device has a non-zero parent serial (it lives on its parent's subnet
// and is not directly addressable). Hidden from the tree until the UI supports
// nesting them under their parent like C++ does.
const isSubDevice = (d: DeviceInfo): boolean =>
  Number(d.parentSerialNumber ?? d.noteParentSerialNumber ?? 0) > 0;

// Prevent duplicate bursts when multiple components trigger fetches at the same time.
let fetchDevicesInFlight: Promise<void> | null = null;
let scanInFlight: Promise<DevicesResponse | undefined> | null = null;
/** Options of a scan request that arrived while a scan was already running. */
let queuedScanOptions: ScanOptions | null = null;
/** Options of the scan currently running (null when idle). */
let runningScanOptions: ScanOptions | null = null;
/** A detached backend deep scan (serial COM + sub-ports) is still probing. */
let detachedDeepScanRunning = false;

/** Merge two scan requests, keeping the most demanding option of each. */
function mergeScanOptions(a?: ScanOptions | null, b?: ScanOptions | null): ScanOptions {
  const merged: ScanOptions = { ...(a ?? {}), ...(b ?? {}) };
  const timeout = Math.max(a?.timeout ?? 0, b?.timeout ?? 0);
  if (timeout > 0) merged.timeout = timeout;
  merged.mode = a?.mode === 'full' || b?.mode === 'full' ? 'full' : (a?.mode ?? b?.mode);
  merged.deep = Boolean(a?.deep || b?.deep);
  return merged;
}

/** True when `wanted` asks for more discovery than the scan that is running. */
function wantsDeeperScan(wanted: ScanOptions, running: ScanOptions | null): boolean {
  if (wanted.deep && !running?.deep) return true;
  if (wanted.mode === 'full' && running?.mode !== 'full') return true;
  return false;
}

/**
 * Device Tree State Interface
 */
interface DeviceTreeState {
  // Data
  devices: DeviceInfo[];
  buildings: BuildingInfo[];
  treeData: TreeNode[];
  selectedDevice: DeviceInfo | null;
  selectedNodeId: string | null;
  expandedNodes: Set<string>;
  deviceStatuses: Map<number, DeviceStatus>;

  // View Mode (Equipment View vs Project Point View)
  viewMode: 'equipment' | 'projectPoint';
  projectTreeData: TreeNode | null;
  projectTreeLoading: boolean;
  projectTreeError: string | null;
  deviceCapacities: Map<string, any>;

  // UI State
  isLoading: boolean;
  error: string | null;
  filterText: string;
  filterProtocol: string;
  filterBuilding: string;
  showOfflineDevices: boolean;

  // Background sync
  isSyncing: boolean;
  lastSyncTime: Date | null;
  syncInterval: number | null;
  statusMonitorInterval: number | null;

  // Actions: View Mode
  setViewMode: (mode: 'equipment' | 'projectPoint') => void;
  fetchProjectPointTree: () => Promise<void>;
  fetchDeviceCapacity: (serialNumber: string) => Promise<void>;

  // Actions: Data fetching
  fetchDevices: () => Promise<void>;
  refreshDevices: () => Promise<void>;
  scanForDevices: (options?: ScanOptions) => Promise<DevicesResponse | undefined>;
  /**
   * Poll the backend until the detached deep scan (serial COM + TCP sub-ports)
   * finishes, then re-read the device list and report what it added.
   */
  awaitDeepScan: (intervalMs?: number, maxWaitMs?: number) => Promise<void>;
  loadDevicesWithSync: (options?: { skipInitialFetch?: boolean; quiet?: boolean }) => Promise<void>;
  syncDatabaseWithCpp: () => Promise<void>; // Manual cleanup: sync DB with C++ side
  syncDevicePoints: (device: DeviceInfo) => Promise<void>;
  checkIfDeviceNeedsSync: (serialNumber: number) => Promise<boolean>;

  // Actions: Device operations
  addDevice: (device: Partial<DeviceInfo>) => Promise<void>;
  updateDevice: (serialNumber: number, updates: Partial<DeviceInfo>) => Promise<void>;
  deleteDevice: (serialNumber: number) => Promise<void>;
  checkDeviceStatus: (serialNumber: number) => Promise<void>;
  connectDevice: (serialNumber: number) => Promise<void>;
  disconnectDevice: (serialNumber: number) => Promise<void>;

  // Actions: Tree operations
  buildTreeStructure: () => void;
  expandNode: (nodeId: string) => void;
  collapseNode: (nodeId: string) => void;
  expandAll: () => void;
  collapseAll: () => void;
  selectNode: (nodeId: string) => void;
  selectDevice: (device: DeviceInfo | null) => void;

  // Actions: Filtering
  setFilterText: (text: string) => void;
  setFilterProtocol: (protocol: string) => void;
  setFilterBuilding: (building: string) => void;
  toggleShowOfflineDevices: () => void;
  clearFilters: () => void;

  // Actions: Device Navigation
  getNextDevice: () => DeviceInfo | null;
  getPreviousDevice: () => DeviceInfo | null;
  getFilteredDevices: () => DeviceInfo[];

  // Actions: Background services
  startSync: (intervalMs?: number) => void;
  stopSync: () => void;
  startStatusMonitor: (intervalMs?: number) => void;
  stopStatusMonitor: () => void;

  // Actions: Utility
  setError: (error: string | null) => void;
  clearError: () => void;
}

/**
 * Create Device Tree Store
 */
export const useDeviceTreeStore = create<DeviceTreeState>()(
  devtools(
    (set, get) => ({
      // Initial state
      devices: [],
      buildings: [],
      treeData: [],
      selectedDevice: null,
      selectedNodeId: null,
      expandedNodes: new Set<string>(),
      deviceStatuses: new Map<number, DeviceStatus>(),

      // View Mode state
      viewMode: (localStorage.getItem('t3000-tree-view-mode') as 'equipment' | 'projectPoint') || 'equipment',
      projectTreeData: null,
      projectTreeLoading: false,
      projectTreeError: null,
      deviceCapacities: new Map<string, any>(),

      isLoading: false,
      error: null,
      filterText: '',
      filterProtocol: 'All',
      filterBuilding: 'All',
      showOfflineDevices: false,

      isSyncing: false,
      lastSyncTime: null,
      syncInterval: null,
      statusMonitorInterval: null,

      // Fetch devices from API
      fetchDevices: async () => {
        if (fetchDevicesInFlight) {
          return fetchDevicesInFlight;
        }

        fetchDevicesInFlight = (async () => {
          set({ isLoading: true, error: null });
          try {
            const response = await DeviceApiService.getAllDevices();

            // Clean device names (remove null bytes and garbage from C++ buffers).
            // Unknown devices are kept in the store (saved to DB) but hidden from the tree
            // by buildTreeStructure.  Their name is left as-is �?do NOT format them as
            // "Panel X (SN YYYY)" since they don't have real discovery data.
            const cleanedDevices = response.devices
              .map(device => ({
                ...device,
                nameShowOnTree: cleanDeviceName(device.nameShowOnTree, ''),
                productName: cleanDeviceName(device.productName, ''),
              }));

            set({
              devices: cleanedDevices,
              isLoading: false,
              lastSyncTime: new Date(),
            });

            // Seed deviceStatuses from persisted isOnline field (only if scan has run)
            const newStatuses = new Map<number, DeviceStatus>();
            cleanedDevices.forEach((d) => {
              // Only trust persisted status if last_checked is set (scan actually ran)
              if (d.lastChecked) {
                if (d.isOnline === true || d.isOnline === (1 as any)) {
                  newStatuses.set(d.serialNumber, 'online');
                } else {
                  newStatuses.set(d.serialNumber, 'offline');
                }
              }
              // No last_checked �?stays 'unknown' (info icon)
            });
            set({ deviceStatuses: newStatuses });

            // Auto-expand root building on first load (devices directly under building, no subnet level)
            const { expandedNodes } = get();
            if (expandedNodes.size === 0) {
              const nodesToExpand = new Set<string>();
              response.devices.forEach((device) => {
                const rootBuilding = device.mainBuildingName || 'Default_Building';
                nodesToExpand.add(`building-${rootBuilding}`);
              });
              set({ expandedNodes: nodesToExpand });
            }

            get().buildTreeStructure();

            // Auto-select first device if none is selected
            // Use same filtering & sorting as buildTreeStructure so selection matches the tree
            const { selectedDevice, selectDevice, devices, deviceStatuses } = get();

            if (!selectedDevice && devices.length > 0) {
              // Match buildTreeStructure: filter unknown + sort alphabetically
              const isUnknown = (d: DeviceInfo) =>
                !d.nameShowOnTree || d.nameShowOnTree === 'Unknown' || d.nameShowOnTree === '(Unknown)';
              const knownDevices = devices.filter(d => !isUnknown(d));
              // Prefer top-level (parent) devices for the default selection;
              // sub-devices are reachable through their parent in the tree.
              const parentsOnly = knownDevices.filter(d => !isSubDevice(d));
              const selectionPool = parentsOnly.length > 0 ? parentsOnly : knownDevices;

              // Prefer ONLINE devices for the default selection. Offline devices
              // are hidden by default (the offline group starts collapsed), so
              // selecting one would leave the tree with no visible selection.
              const isOnline = (d: DeviceInfo) => deviceStatuses.get(d.serialNumber) === 'online';
              const onlineDevices = selectionPool.filter(isOnline);

              // Restore the last-selected device (online OR offline) so the user
              // returns to the same device after a page reload.
              const lastSerial = localStorage.getItem('t3.lastSelectedDevice');
              const lastDevice = lastSerial
                ? selectionPool.find(d => String(d.serialNumber) === lastSerial)
                : null;

              if (lastDevice) {
                selectDevice(lastDevice);
                // If the restored device is offline/unknown, reveal the offline
                // group so it is visible in the tree (both views).
                if (deviceStatuses.get(lastDevice.serialNumber) !== 'online') {
                  set({ showOfflineDevices: true });
                  get().buildTreeStructure();
                }
              } else {
                // Default to the first ONLINE device; fall back to the first
                // known device when no online status is confirmed yet.
                const firstDevice =
                  onlineDevices.length > 0
                    ? onlineDevices[0]
                    : (selectionPool.length > 0 ? selectionPool[0] : null);
                if (firstDevice) {
                  selectDevice(firstDevice);
                }
              }
            }

            // Update status bar with device counts from DB
            const allDevices = response.devices;
            const isUnknownDevice = (d: any) => {
              const name = (d.productName || d.showLabelName || '').trim();
              return !name || name === '(Unknown)' || name === 'Unknown';
            };
            const visible = allDevices.filter((d: any) => !isUnknownDevice(d));
            const hidden = allDevices.filter((d: any) => isUnknownDevice(d));
            const onlineList = visible.filter((d: any) => d.isOnline === 1 || d.isOnline === true);
            const offlineList = visible.filter((d: any) => !(d.isOnline === 1 || d.isOnline === true));
            const parts: string[] = [];
            if (onlineList.length > 0) {
              parts.push(`${onlineList.length} online (${onlineList.map((d: any) => d.productName).join(', ')})`);
            }
            if (offlineList.length > 0) {
              const names = offlineList.map((d: any) => d.productName).join(', ');
              parts.push(`${offlineList.length} offline (${names})`);
            }
            if (hidden.length > 0) {
              const sns = hidden.map((d: any) => `SN${d.serialNumber}`).join(', ');
              parts.push(`${hidden.length} unknown (${sns})`);
            }
            useStatusBarStore.getState().setMessage(parts.join(' | '), 'success');
          } catch (error) {
            const errorMessage = error instanceof Error ? error.message : 'Failed to fetch devices';
            set({
              error: errorMessage,
              isLoading: false,
            });

            // Send error to status bar instead of inline display
            useStatusBarStore.getState().setMessage(`Error: ${errorMessage}`, 'error');
            LogUtil.Error('Device fetch error:', errorMessage);
          } finally {
            fetchDevicesInFlight = null;
          }
        })();

        return fetchDevicesInFlight;
      },

      // Refresh devices (alias for fetchDevices)
      refreshDevices: async () => {
        await get().fetchDevices();
      },

      // Scan for new devices
      scanForDevices: async (options?: ScanOptions) => {
        // Only one scan may run at a time — the serial COM ports cannot be probed
        // concurrently. A second request joins the running scan instead of being
        // dropped, so the refresh button always ends up with fresh data.
        if (scanInFlight) {
          // A second request joins the running scan instead of being dropped, but it
          // may ask for more than the running one does (deep serial/sub-port
          // probing). Remember the strongest request and let the running scan start
          // one more pass when it finishes.
          const merged = mergeScanOptions(queuedScanOptions, options);
          if (wantsDeeperScan(merged, runningScanOptions)) {
            queuedScanOptions = merged;
            if (!options?.quiet) {
              useStatusBarStore
                .getState()
                .setMessage(
                  'A device scan is already running — the deeper scan will start when it finishes...',
                  'info'
                );
            }
          } else {
            useStatusBarStore
              .getState()
              .setMessage('A device scan is already running — waiting for it to finish...', 'info');
          }
          const joined = await scanInFlight;
          // A request that arrived while the drain loop was finishing may not have
          // been picked up ? run it instead of dropping it.
          if (queuedScanOptions && !scanInFlight) {
            const next = queuedScanOptions;
            queuedScanOptions = null;
            return get().scanForDevices(next);
          }
          return joined;
        }

        runningScanOptions = options ?? null;
        // The scan body is a plain function so the queued (stronger) request can
        // run inside the same shared promise ? every caller then waits for the
        // discovery it asked for, not just for the first pass.
        const runScanOnce = async (opts?: ScanOptions): Promise<DevicesResponse | undefined> => {
          const { setMessage } = useStatusBarStore.getState();
          if ((opts?.mode ?? 'full') === 'full' && detachedDeepScanRunning) {
            if (!opts?.quiet) {
              setMessage(
                'Waiting for the background deep scan to finish before the full scan...',
                'info'
              );
            }
            await get().awaitDeepScan();
            detachedDeepScanRunning = false;
          }

          try {
            if (!opts?.quiet) {
              setMessage(
                opts?.mode === 'udp'
                  ? brandNow('Scanning the network (UDP) for T3000 devices...')
                  : brandNow('Scanning network + serial (COM) ports for T3000 devices...'),
                'info'
              );
            }
            const response = await DeviceApiService.scanAndRefreshDevices(
              opts?.timeout ?? 8,
              opts?.mode ?? 'full',
              opts?.deep ?? false
            );

            const cleanedDevices = response.devices
              .map(device => ({
                ...device,
                nameShowOnTree: cleanDeviceName(device.nameShowOnTree, ''),
                productName: cleanDeviceName(device.productName, ''),
              }));

            const newStatuses = new Map<number, DeviceStatus>();
            cleanedDevices.forEach((d) => {
              if (d.lastChecked) {
                newStatuses.set(d.serialNumber, d.isOnline === true || d.isOnline === (1 as any) ? 'online' : 'offline');
              }
            });

            // Merge instead of replace: the FFI panel-list sync can run
            // concurrently, and its devices may have been written after this
            // scan response was built. The scan's own record wins for a serial
            // it returned (fresher status), everything else is preserved.
            // Keep ALL devices in the store — buildTreeStructure splits online
            // (top) and offline (collapsible group at bottom).
            const mergedDevices = new Map<number, DeviceInfo>();
            get().devices.forEach((d) => mergedDevices.set(d.serialNumber, d));
            cleanedDevices.forEach((d) => mergedDevices.set(d.serialNumber, d));
            const mergedStatuses = new Map(get().deviceStatuses);
            newStatuses.forEach((status, serial) => mergedStatuses.set(serial, status));

            set({
              devices: Array.from(mergedDevices.values()),
              deviceStatuses: mergedStatuses,
              lastSyncTime: new Date(),
            });
            get().buildTreeStructure();
            const scannedCount = response.scanned ?? 0;
            const parts: string[] = [`${scannedCount} device(s) found`];
            if (response.serial_count) parts.push(`${response.serial_count} serial`);
            if (response.udp_count) parts.push(`${response.udp_count} UDP`);
            if (response.tcp_sub_count) parts.push(`${response.tcp_sub_count} TCP sub-port`);
            if (!opts?.quiet) {
              setMessage(`Scan complete — ${parts.join(', ')}`, 'success');
            }

            // Serial + TCP sub-port probing runs detached in the backend; poll
            // once it started so the tree picks up those devices when they land.
            if (response.deep_scan === 'running') {
              if (!opts?.quiet) {
                setMessage('Deep scan (serial + sub-ports) running in the background...', 'info');
              }
              detachedDeepScanRunning = true;
              void get().awaitDeepScan().finally(() => {
                detachedDeepScanRunning = false;
              });
            }
            return response;
          } catch (error) {
            const reason = error instanceof Error ? error.message : String(error);
            LogUtil.Error('[scanForDevices] Scan failed:', error);
            setMessage(`Network scan failed — ${reason}`, 'warning');
            return undefined;
          }
        };

        scanInFlight = (async () => {
          let last: DevicesResponse | undefined;
          try {
            last = await runScanOnce(options);
            while (queuedScanOptions) {
              const next = queuedScanOptions;
              queuedScanOptions = null;
              runningScanOptions = mergeScanOptions(runningScanOptions, next);
              last = (await runScanOnce(next)) ?? last;
            }
          } finally {
            runningScanOptions = null;
          }
          return last;
        })();

        try {
          return await scanInFlight;
        } finally {
          scanInFlight = null;
        }
      },

      // Poll the detached deep scan (serial COM + TCP sub-ports) until it
      // finishes, then refresh the tree from the DB it wrote into.
      awaitDeepScan: async (intervalMs = 2000, maxWaitMs = 120000) => {
        const { setMessage } = useStatusBarStore.getState();
        const started = Date.now();
        while (Date.now() - started < maxWaitMs) {
          await new Promise((resolve) => setTimeout(resolve, intervalMs));
          let status: { running?: boolean; found?: number };
          try {
            status = await DeviceApiService.getDeepScanStatus();
          } catch (error) {
            // Endpoint unavailable or server restarted: stop polling quietly.
            LogUtil.Error('[awaitDeepScan] status check failed:', error);
            return;
          }
          if (status.running) continue;

          await get().fetchDevices();
          const found = status.found ?? 0;
          setMessage(
            found > 0
              ? `Deep scan finished — ${found} serial/sub-port device(s) added`
              : 'Deep scan finished — no serial/sub-port devices found',
            found > 0 ? 'success' : 'info'
          );
          return;
        }
        LogUtil.Error('[awaitDeepScan] gave up waiting for the deep scan');
      },

      // Phase 1 of device loading: pull the device list from T3000 (FFI action 4
      // "message action") and mirror it into the DB. Fast, no network probing —
      // the slow discovery is a separate step (scanForDevices).
      loadDevicesWithSync: async (options) => {
        const { setMessage } = useStatusBarStore.getState();
        const skipInitialFetch = Boolean(options?.skipInitialFetch);
        // Suppress only the success summaries; warnings/errors still surface.
        const quiet = Boolean(options?.quiet);

        try {
          // Step 1: Optional load from DB (instant)
          if (!skipInitialFetch) {
            if (!quiet) setMessage('Loading devices from database...', 'info');
            await get().fetchDevices();

            const { devices } = get();
            if (devices.length === 0) {
              setMessage('No devices in database', 'warning');
            }
          }

          // Step 2: Sync device list with T3000
          if (!quiet) setMessage(brandNow('Syncing device list with T3000...'), 'info');

          // Initialize T3Transport with FFI
          const transport = new T3Transport({
            apiBaseUrl: `${API_BASE_URL}/api`
          });
          await transport.connect('ffi');

          // Call action 4: GET_PANELS_LIST
          const response = await transport.getDeviceList();

          // Surface FFI failures instead of silently doing nothing: the C++
          // returns `{error: "MFC application not initialized"}` (code -2) or a
          // T3000_PANELS_WARMUP guard, and both used to end up as a vague
          // "No devices found in T3000".
          if (!response?.success) {
            const cpp = (response?.data ?? {}) as { error?: string; code?: string };
            const reason = cpp.error || response?.error || response?.message || 'unknown FFI error';
            throw new Error(`${brandNow('T3000')} panel list unavailable: ${reason}${cpp.code ? ` (${cpp.code})` : ''}`);
          }

          // Check if response has data
          if (response && response.data && response.data.data) {
            const panels = response.data.data;

            // An empty array means the C++ engine's UDP discovery knows nothing.
            // That is expected on an RS485 install: `g_bacnet_panel_info` is
            // filled only from 0x64/0x65 replies, so Tstat10/TSTAT7 devices on a
            // COM port never appear here. They are imported from T3000's own
            // building database instead (`ALL_NODE`), which is why the tree can
            // still be populated. Saving zero panels would otherwise report
            // "failed to save any to database".
            if (Array.isArray(panels) && panels.length === 0) {
              setMessage(
                brandNow('T3000 UDP panel list is empty — serial (RS485) devices come from the T3000 database'),
                'info'
              );
              await transport.disconnect();
              return;
            }

            // Mirrors OFFLINE_GRACE_SECS in the backend: a panel is only "online"
            // when the C++ engine heard from it recently. Forcing is_online = 1
            // here made stale panels look live forever and defeated the debounced
            // offline marking of the scan path.
            const OFFLINE_GRACE_SECS = 300;
            const nowSecs = Date.now() / 1000;
            const panelOnlineState = (panel: any): { isOnline: 1 | 0; lastChecked?: string } => {
              const onlineTime = Number(panel.online_time ?? 0);
              if (!Number.isFinite(onlineTime) || onlineTime <= 0) return { isOnline: 0 };
              return {
                isOnline: nowSecs - onlineTime <= OFFLINE_GRACE_SECS ? 1 : 0,
                lastChecked: new Date(onlineTime * 1000).toISOString(),
              };
            };

            // Filter out unknown devices before processing
            const _knownPanels = panels.filter((_panel: any) => {
              const name = (_panel.panel_name || _panel.panelName || '').trim();
              return name !== '(Unknown)' && name !== '';
            });

            // Save ALL panels to database (including Unknown ones)
            // Tree display will filter them out later via buildTreeFromDevices
            let savedCount = 0;
            let failedCount = 0;
            try {
              const db = new T3Database(`${API_BASE_URL}/api`);

              for (const panel of panels) {
                let serialNumber: number | undefined;
                let deviceData: any = undefined;
                let onlineState: { isOnline: 1 | 0; lastChecked?: string } = { isOnline: 0 };
                try {
                  serialNumber = panel.serial_number || panel.serialNumber;

                  // Keep raw panel_name (including "(Unknown)") �?do NOT format as
                  // "Panel X (SN YYYY)" since unknown devices should be hidden.
                  const rawPanelName = panel.panel_name || panel.panelName;
                  const panelName = cleanDeviceName(rawPanelName, '');
                  const panelNumber = panel.panel_number || panel.Panel_Number;
                  onlineState = panelOnlineState(panel);

                  deviceData = {
                    SerialNumber: serialNumber,
                    Product_Name: panelName,
                    Product_ID: panel.pid || panel.Product_ID || null,
                    Panel_Number: panelNumber,
                    MainBuilding_Name: 'Default_Building',
                    Building_Name: 'Local View',
                    show_label_name: panelName,
                    is_online: onlineState.isOnline,
                    ...(onlineState.lastChecked ? { last_checked: onlineState.lastChecked } : {}),
                    // Don't set description - let backend handle it or leave null
                  };

                  // Add BACnet_MSTP_MAC_ID if available (from object_instance)
                  if (panel.object_instance !== undefined && panel.object_instance !== null) {
                    deviceData.BACnet_MSTP_MAC_ID = panel.object_instance;
                  }

                  await db.devices.create(deviceData);
                  savedCount++;
                } catch (error: any) {
                  // Create may fail if device already exists �?try update to at least refresh online status
                  const isDuplicate =
                    serialNumber !== undefined &&
                    /duplicate|already exists/i.test(`${error?.message ?? ''} ${String(error)}`);
                  if (isDuplicate) {
                    try {
                      // The panel list may *confirm* a device is online, but only
                      // the discovery scan may declare one offline (the backend
                      // debounces that after OFFLINE_GRACE_SECS). Writing
                      // `is_online: 0` here would race with a concurrently
                      // running scan and flip a device the scan just found.
                      const onlineFields: Record<string, unknown> = onlineState.isOnline === 1
                        ? {
                            is_online: 1,
                            ...(onlineState.lastChecked ? { last_checked: onlineState.lastChecked } : {}),
                          }
                        : {};
                      // Nothing to update when the panel list cannot confirm the
                      // device is online — skip the request instead of writing an
                      // empty body.
                      if (Object.keys(onlineFields).length === 0) {
                        savedCount++;
                        continue;
                      }
                      await fetch(`${API_BASE_URL}/api/t3_device/devices/${serialNumber}`, {
                        method: 'PUT',
                        headers: { 'Content-Type': 'application/json' },
                        body: JSON.stringify(onlineFields),
                      });
                      savedCount++;
                      continue;
                    } catch (updateErr) {
                      LogUtil.Error(`[loadDevicesWithSync] Update also failed for ${serialNumber}:`, updateErr);
                    }
                  }
                  failedCount++;
                  LogUtil.Error(`[loadDevicesWithSync] Failed to save device ${serialNumber ?? 'UNKNOWN'}:`, error);
                  LogUtil.Error('[loadDevicesWithSync] Device data was:', deviceData ?? 'NOT_SET');
                  LogUtil.Error('[loadDevicesWithSync] Error details:', error?.message || error);
                }
              }
            } catch (dbError) {
              LogUtil.Warn('[loadDevicesWithSync] Database operations failed:', dbError);
            }

            // Show detailed statistics
            if (savedCount > 0) {
              if (!quiet) {
                setMessage(`Found ${panels.length} device(s), saved ${savedCount} successfully${failedCount > 0 ? `, ${failedCount} failed` : ''}`, savedCount === panels.length ? 'success' : 'warning');
              }
            } else {
              setMessage(`Found ${panels.length} device(s) but failed to save any to database`, 'error');
            }

            // Offline marking is owned by the backend scan path, which debounces it
            // (a device is only flipped after OFFLINE_GRACE_SECS of silence). Doing it
            // here from the FFI panel list would reset last_checked on every page load
            // and defeat that grace period — and action 4 can return a stale list.
            // This phase only adds/refreshes devices.

            // Step 3: Reload from DB to get updated list
            await get().fetchDevices();

            // Show final summary: FFI result vs DB state (with device names)
            const { devices: updatedDevices, selectDevice, deviceStatuses: finalStatuses } = get();
            const ffiNames = panels.map((p: any) => p.panel_name || p.panelName || '').filter(Boolean);
            const isUnknown = (d: DeviceInfo) => {
              const name = (d.productName || d.showLabelName || '').trim();
              return !name || name === '(Unknown)' || name === 'Unknown';
            };
            const visibleDevs = updatedDevices.filter(d => !isUnknown(d));
            const hiddenDevs = updatedDevices.filter(d => isUnknown(d));
            const onlineList = visibleDevs.filter(d => finalStatuses.get(d.serialNumber) === 'online');
            const offlineList = visibleDevs.filter(d => finalStatuses.get(d.serialNumber) === 'offline');
            const summaryParts: string[] = [];
            if (ffiNames.length > 0) summaryParts.push(`FFI: ${ffiNames.join(', ')}`);
            if (onlineList.length > 0) summaryParts.push(`${onlineList.length} online (${onlineList.map(d => d.nameShowOnTree).join(', ')})`);
            if (offlineList.length > 0) summaryParts.push(`${offlineList.length} offline (${offlineList.map(d => d.nameShowOnTree).join(', ')})`);
            if (hiddenDevs.length > 0) summaryParts.push(`${hiddenDevs.length} unknown (${hiddenDevs.map(d => `SN${d.serialNumber}`).join(', ')})`);
            if (!quiet) {
              setMessage(summaryParts.join(' | '), offlineList.length > 0 ? 'warning' : 'success');
            }

            if (updatedDevices.length > 0) {
              // Keep the current selection if it is still a valid, addressable
              // device. Otherwise pick the first valid device (online first).
              const { selectedDevice: currentSel } = get();
              const isValid = (d: DeviceInfo) => {
                const name = (d.nameShowOnTree || '').trim();
                return (
                  name &&
                  name !== '(Unknown)' &&
                  name !== 'Unknown' &&
                  !/^Device \d+$/.test(name)
                );
              };
              const stillSelected =
                currentSel &&
                updatedDevices.some((d) => d.serialNumber === currentSel.serialNumber && isValid(d));

              if (!stillSelected) {
                const validDevices = updatedDevices.filter(isValid);
                validDevices.sort((a, b) => {
                  const aOnline = finalStatuses.get(a.serialNumber) === 'online';
                  const bOnline = finalStatuses.get(b.serialNumber) === 'online';
                  if (aOnline !== bOnline) return aOnline ? -1 : 1;
                  return a.nameShowOnTree.localeCompare(b.nameShowOnTree);
                });
                if (validDevices.length > 0) {
                  selectDevice(validDevices[0]);
                }
              }
            }
          } else {
            LogUtil.Warn('[loadDevicesWithSync] No panel list in response:', response);
            setMessage(
              brandNow('T3000 UDP panel list is empty — serial (RS485) devices come from the T3000 database'),
              'info'
            );
          }

          await transport.disconnect();

          // Phase 2 (deep discovery) is intentionally NOT chained here: callers run
          // it as its own step so the device list and the slow scan stay separable.
        } catch (error) {
          LogUtil.Error('[loadDevicesWithSync] Failed:', error);
          const errorMsg = error instanceof Error ? error.message : 'Failed to load devices';
          setMessage(errorMsg, 'error');
        }
      },

      // Check if device needs sync (DB is empty)
      checkIfDeviceNeedsSync: async (serialNumber: number): Promise<boolean> => {
        try {
          const response = await fetch(`${API_BASE_URL}/api/t3_device/devices/${serialNumber}/points-count`);
          if (!response.ok) return false;

          const data = await response.json();
          const { inputCount, outputCount, variableCount } = data;

          // If all counts are zero, DB is empty - need sync
          return inputCount === 0 && outputCount === 0 && variableCount === 0;
        } catch (error) {
          LogUtil.Warn('[checkIfDeviceNeedsSync] Failed:', error);
          return false; // On error, don't auto-sync
        }
      },

      // Clear all devices from database via API
      syncDatabaseWithCpp: async () => {
        const { setMessage } = useStatusBarStore.getState();

        try {
          setMessage('Removing all devices from list...', 'info');

          // Call API to delete all devices
          const response = await fetch(`${API_BASE_URL}/api/t3_device/devices`, {
            method: 'DELETE',
          });

          if (!response.ok) {
            throw new Error(`HTTP error! status: ${response.status}`);
          }

          const result = await response.json();
          const deletedCount = result.rows_affected || 0;

          if (deletedCount > 0) {
            setMessage(`Removed ${deletedCount} device(s) from list`, 'success');
          } else {
            setMessage('No devices to remove', 'info');
          }

          // Clear the state and reload
          set({ devices: [], selectedDevice: null, selectedNodeId: null });
          get().buildTreeStructure();

        } catch (error) {
          LogUtil.Error('[syncDatabaseWithCpp] Error:', error);
          setMessage('Failed to remove devices', 'error');
        }
      },

      // Sync device point data from T3000 via FFI
      syncDevicePoints: async (device: DeviceInfo) => {
        const { setMessage } = useStatusBarStore.getState();

        setMessage(`Syncing data for ${device.nameShowOnTree}...`, 'info');

        try {
          const [inputsResult, outputsResult, variablesResult] = await Promise.all([
            PanelDataRefreshService.refreshAllInputs(device.serialNumber),
            PanelDataRefreshService.refreshAllOutputs(device.serialNumber),
            PanelDataRefreshService.refreshAllVariables(device.serialNumber),
          ]);

          const inputCount = inputsResult.savedCount || inputsResult.itemCount || 0;
          const outputCount = outputsResult.savedCount || outputsResult.itemCount || 0;
          const variableCount = variablesResult.savedCount || variablesResult.itemCount || 0;

          setMessage(
            `Synced ${device.nameShowOnTree}: ${inputCount} inputs, ${outputCount} outputs, ${variableCount} variables`,
            'success'
          );
        } catch (error) {
          LogUtil.Error('[syncDevicePoints] Failed:', error);
          setMessage(`Failed to sync ${device.nameShowOnTree}, showing cached data`, 'warning');
        }
      },

      // Add new device
      addDevice: async (device: Partial<DeviceInfo>) => {
        set({ error: null });
        try {
          const newDevice = await DeviceApiService.createDevice(device);
          set((state) => ({
            devices: [...state.devices, newDevice],
          }));
          get().buildTreeStructure();
        } catch (error) {
          set({
            error: error instanceof Error ? error.message : 'Failed to add device',
          });
          throw error;
        }
      },

      // Update device
      updateDevice: async (serialNumber: number, updates: Partial<DeviceInfo>) => {
        set({ error: null });
        try {
          const updatedDevice = await DeviceApiService.updateDevice(serialNumber, updates);
          // Guard: if the API returned a malformed object (no serialNumber), fall back to
          // merging the updates into the existing local device so selectedDevice is never broken.
          const safeDevice: DeviceInfo = updatedDevice?.serialNumber
            ? updatedDevice
            : (() => {
              const merged = { ...(get().devices.find(d => d.serialNumber === serialNumber)!), ...updates };
              return {
                ...merged,
                nameShowOnTree: (updates as any).showLabelName || merged.showLabelName || merged.productName || `Device ${serialNumber}`,
              };
            })();
          set((state) => ({
            devices: state.devices.map((d) =>
              d.serialNumber === serialNumber ? safeDevice : d
            ),
            // Also update selectedDevice so the UI header reflects the new name immediately
            selectedDevice:
              state.selectedDevice?.serialNumber === serialNumber
                ? safeDevice
                : state.selectedDevice,
            // Device list changed — invalidate the project point tree cache
            projectTreeData: null,
          }));
          get().buildTreeStructure();
        } catch (error) {
          set({
            error: error instanceof Error ? error.message : 'Failed to update device',
          });
          throw error;
        }
      },

      // Delete device
      deleteDevice: async (serialNumber: number) => {
        set({ error: null });
        try {
          await DeviceApiService.deleteDevice(serialNumber);
          set((state) => ({
            devices: state.devices.filter((d) => d.serialNumber !== serialNumber),
            selectedDevice:
              state.selectedDevice?.serialNumber === serialNumber
                ? null
                : state.selectedDevice,
            // Device list changed — invalidate the project point tree cache
            projectTreeData: null,
          }));
          get().buildTreeStructure();
        } catch (error) {
          set({
            error: error instanceof Error ? error.message : 'Failed to delete device',
          });
          throw error;
        }
      },

      // Check device online status
      checkDeviceStatus: async (serialNumber: number) => {
        try {
          const statusResult = await DeviceApiService.checkDeviceStatus(serialNumber);
          set((state) => {
            const newStatuses = new Map(state.deviceStatuses);
            newStatuses.set(serialNumber, statusResult.status);
            return { deviceStatuses: newStatuses };
          });
        } catch (error) {
          LogUtil.Error(`Failed to check status for device ${serialNumber}:`, error);
        }
      },

      // Connect to device
      connectDevice: async (serialNumber: number) => {
        try {
          await DeviceApiService.connectDevice(serialNumber);
        } catch (error) {
          LogUtil.Error(`Failed to connect to device ${serialNumber}:`, error);
          throw error;
        }
      },

      // Disconnect from device
      disconnectDevice: async (serialNumber: number) => {
        try {
          await DeviceApiService.disconnectDevice(serialNumber);
        } catch (error) {
          LogUtil.Error(`Failed to disconnect from device ${serialNumber}:`, error);
          throw error;
        }
      },

      // Build tree structure from flat device list
      buildTreeStructure: () => {
        const { devices, filterText, filterProtocol, filterBuilding, showOfflineDevices, deviceStatuses, expandedNodes } = get();

        // Apply filters
        let filteredDevices = [...devices];

        if (filterText) {
          const searchLower = filterText.toLowerCase();
          filteredDevices = filteredDevices.filter(
            (d) =>
              d.nameShowOnTree.toLowerCase().includes(searchLower) ||
              d.serialNumber.toString().includes(searchLower) ||
              d.ipAddress?.toLowerCase().includes(searchLower)
          );
        }

        if (filterProtocol !== 'All') {
          filteredDevices = filteredDevices.filter((d) => d.protocol === filterProtocol);
        }

        if (filterBuilding !== 'All') {
          filteredDevices = filteredDevices.filter(
            (d) => d.mainBuildingName === filterBuilding || d.buildingName === filterBuilding
          );
        }

        // Hide unknown devices from the tree — they are saved to DB but have no
        // real discovery data and would clutter the UI with empty entries.
        const isUnknownDevice = (d: DeviceInfo) =>
          !d.nameShowOnTree || d.nameShowOnTree === 'Unknown' || d.nameShowOnTree === '(Unknown)';
        filteredDevices = filteredDevices.filter(d => !isUnknownDevice(d));

        // Split into online (top) and offline (collapsible group at bottom).
        // Sub-devices follow their parent's bucket; orphan sub-devices (parent
        // missing from this view) use their own status.
        const byName = (a: DeviceInfo, b: DeviceInfo) => a.nameShowOnTree.localeCompare(b.nameShowOnTree);
        const subByParent = new Map<number, DeviceInfo[]>();
        const topLevelDevices: DeviceInfo[] = [];
        filteredDevices.forEach((d) => {
          const pid = Number(d.parentSerialNumber ?? d.noteParentSerialNumber ?? 0);
          if (pid > 0) {
            if (!subByParent.has(pid)) subByParent.set(pid, []);
            subByParent.get(pid)!.push(d);
          } else {
            topLevelDevices.push(d);
          }
        });
        const isTopOnline = (d: DeviceInfo) => deviceStatuses.get(d.serialNumber) === 'online';
        const onlineDevices: DeviceInfo[] = [];
        const offlineDevices: DeviceInfo[] = [];
        const topLevelSerials = new Set(topLevelDevices.map((d) => d.serialNumber));
        topLevelDevices.forEach((d) => {
          const bucket = isTopOnline(d) ? onlineDevices : offlineDevices;
          bucket.push(d, ...(subByParent.get(d.serialNumber) || []));
        });
        // Orphan sub-devices whose parent is missing from this view
        filteredDevices.forEach((d) => {
          const pid = Number(d.parentSerialNumber ?? d.noteParentSerialNumber ?? 0);
          if (pid > 0 && !topLevelSerials.has(pid)) {
            (isTopOnline(d) ? onlineDevices : offlineDevices).push(d);
          }
        });
        onlineDevices.sort(byName);
        offlineDevices.sort(byName);

        // Use treeBuilder utility to construct tree (online devices only at top)
        const treeNodes = buildTreeFromDevices(onlineDevices, expandedNodes, deviceStatuses);

        // Append offline group (leaf) + its devices as flat siblings inside the building
        if (offlineDevices.length > 0) {
          const offlineGroupNode: TreeNode = {
            id: 'offline-group',
            type: 'device',
            label: showOfflineDevices
              ? 'Hide offline devices'
              : `Show ${offlineDevices.length} more offline`,
            icon: 'Devices3',
            expanded: showOfflineDevices,
            level: 1,
          };

          const extraNodes: TreeNode[] = showOfflineDevices
            ? [offlineGroupNode, ...buildFlatDeviceNodes(offlineDevices, expandedNodes, deviceStatuses)]
            : [offlineGroupNode];

          if (treeNodes.length > 0) {
            const lastBuilding = treeNodes[treeNodes.length - 1];
            lastBuilding.children = [...(lastBuilding.children || []), ...extraNodes];
          } else {
            treeNodes.push(...extraNodes);
          }
        }

        // Extract buildings list for filter dropdown
        const buildingMap = new Map<string, DeviceInfo[]>();
        filteredDevices.forEach((device) => {
          const buildingKey = device.mainBuildingName || device.buildingName || 'Unknown Building';
          if (!buildingMap.has(buildingKey)) {
            buildingMap.set(buildingKey, []);
          }
          buildingMap.get(buildingKey)!.push(device);
        });

        const buildingsList: BuildingInfo[] = Array.from(buildingMap.entries()).map(
          ([name, devicesInBuilding]) => ({
            id: name,
            name,
            protocol: devicesInBuilding[0]?.protocol || 'Unknown',
            deviceCount: devicesInBuilding.length,
            ipAddress: devicesInBuilding[0]?.ipAddress,
            port: devicesInBuilding[0]?.port?.toString(),
          })
        );

        set({ treeData: treeNodes, buildings: buildingsList });
      },

      // Expand tree node
      expandNode: (nodeId: string) => {
        set((state) => {
          const newExpanded = new Set(state.expandedNodes);
          newExpanded.add(nodeId);
          return { expandedNodes: newExpanded };
        });
        get().buildTreeStructure();
      },

      // Collapse tree node
      collapseNode: (nodeId: string) => {
        set((state) => {
          const newExpanded = new Set(state.expandedNodes);
          newExpanded.delete(nodeId);
          return { expandedNodes: newExpanded };
        });
        get().buildTreeStructure();
      },

      // Expand all nodes
      expandAll: () => {
        const allNodeIds = new Set<string>();
        const collectIds = (nodes: TreeNode[]) => {
          nodes.forEach((node) => {
            allNodeIds.add(node.id);
            if (node.children) collectIds(node.children);
          });
        };
        collectIds(get().treeData);
        set({ expandedNodes: allNodeIds });
        get().buildTreeStructure();
      },

      // Collapse all nodes
      collapseAll: () => {
        set({ expandedNodes: new Set() });
        get().buildTreeStructure();
      },

      // Select tree node
      selectNode: (nodeId: string) => {
        const findNode = (nodes: TreeNode[], id: string): TreeNode | null => {
          for (const node of nodes) {
            if (node.id === id) return node;
            if (node.children) {
              const found = findNode(node.children, id);
              if (found) return found;
            }
          }
          return null;
        };

        const node = findNode(get().treeData, nodeId);
        set({
          selectedNodeId: nodeId,
          selectedDevice: node?.data || null,
        });

        // Update status bar with selected device
        if (node?.data) {
          const { setDeviceLabel } = useStatusBarStore.getState();
          setDeviceLabel(node.data.nameShowOnTree || node.data.productName || '', node.data.serialNumber, node.data.panelId ?? node.data.panelNumber);
        }

        // Persist selection so it survives page refresh
        if (node?.data) {
          localStorage.setItem('t3.lastSelectedDevice', String(node.data.serialNumber));
          // Notify the MCP server so device_current tool knows the UI selection
          fetch(`${API_BASE_URL}/api/mcp/current-device`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ serial_number: node.data.serialNumber, device_name: node.data.showLabelName ?? node.data.productName ?? null }),
          }).catch(() => {});
        }
      },

      // Select device directly
      selectDevice: async (device: DeviceInfo | null) => {
        set({
          selectedDevice: device,
          selectedNodeId: device ? `device-${device.serialNumber}` : null,
        });

        // Update status bar with selected device
        if (device) {
          const { setDeviceLabel } = useStatusBarStore.getState();
          setDeviceLabel(device.nameShowOnTree || device.productName || '', device.serialNumber, device.panelId ?? device.panelNumber);
        }

        // Persist selection so it survives page refresh
        if (device) {
          localStorage.setItem('t3.lastSelectedDevice', String(device.serialNumber));
          // Notify the MCP server so device_current tool knows the UI selection
          fetch(`${API_BASE_URL}/api/mcp/current-device`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ serial_number: device.serialNumber, device_name: device.showLabelName ?? device.productName ?? null }),
          }).catch(() => {}); // fire-and-forget, don't block UI
        } else {
          localStorage.removeItem('t3.lastSelectedDevice');
        }

        // Smart auto-sync: Check if device needs sync (DB is empty)
        if (device) {
          const needsSync = await get().checkIfDeviceNeedsSync(device.serialNumber);
          if (needsSync) {
            // DB is empty, auto-sync from device
            await get().syncDevicePoints(device);
          } 
        }
      },

      // Filter actions
      setFilterText: (text: string) => {
        set({ filterText: text });
        get().buildTreeStructure();
      },

      setFilterProtocol: (protocol: string) => {
        set({ filterProtocol: protocol });
        get().buildTreeStructure();
      },

      setFilterBuilding: (building: string) => {
        set({ filterBuilding: building });
        get().buildTreeStructure();
      },

      toggleShowOfflineDevices: () => {
        const { showOfflineDevices, selectedDevice, deviceStatuses, devices } = get();
        const willShow = !showOfflineDevices;

        set({ showOfflineDevices: willShow });

        // When collapsing the offline group, the currently selected offline device
        // becomes hidden. Fall back to selecting the first online device instead.
        if (!willShow && selectedDevice) {
          const selectedStatus = deviceStatuses.get(selectedDevice.serialNumber);
          if (selectedStatus !== 'online') {
            const onlineDevices = devices
              .filter((d) => !isSubDevice(d) && deviceStatuses.get(d.serialNumber) === 'online')
              .sort((a, b) => a.nameShowOnTree.localeCompare(b.nameShowOnTree));
            if (onlineDevices.length > 0) {
              get().selectNode(`device-${onlineDevices[0].serialNumber}`);
            } else {
              set({ selectedDevice: null, selectedNodeId: null });
            }
          }
        }

        get().buildTreeStructure();
      },

      clearFilters: () => {
        set({
          filterText: '',
          filterProtocol: 'All',
          filterBuilding: 'All',
          showOfflineDevices: false,
        });
        get().buildTreeStructure();
      },

      // Get filtered devices list (applies same filters as buildTreeStructure)
      getFilteredDevices: () => {
        const { devices, filterText, filterProtocol, filterBuilding, deviceStatuses } = get();

        let filteredDevices = [...devices];

        if (filterText) {
          const searchLower = filterText.toLowerCase();
          filteredDevices = filteredDevices.filter(
            (d) =>
              d.nameShowOnTree.toLowerCase().includes(searchLower) ||
              d.serialNumber.toString().includes(searchLower) ||
              d.ipAddress?.toLowerCase().includes(searchLower)
          );
        }

        if (filterProtocol !== 'All') {
          filteredDevices = filteredDevices.filter((d) => d.protocol === filterProtocol);
        }

        if (filterBuilding !== 'All') {
          filteredDevices = filteredDevices.filter(
            (d) => d.mainBuildingName === filterBuilding || d.buildingName === filterBuilding
          );
        }

        // Hide sub-devices — only top-level (parent) devices are navigable.
        filteredDevices = filteredDevices.filter(d => !isSubDevice(d));

        // Sort: online first, then offline; alphabetically within each group
        const statusRank = (d: DeviceInfo): number => {
          const s = deviceStatuses.get(d.serialNumber);
          if (s === 'online') return 0;
          if (s === 'offline') return 1;
          return 2;
        };
        filteredDevices.sort((a, b) => {
          const rankDiff = statusRank(a) - statusRank(b);
          if (rankDiff !== 0) return rankDiff;
          return a.nameShowOnTree.localeCompare(b.nameShowOnTree);
        });

        return filteredDevices;
      },

      // Get next device in filtered list
      getNextDevice: () => {
        const { selectedDevice } = get();
        const filteredDevices = get().getFilteredDevices();


        if (!selectedDevice) {
          return null;
        }

        if (filteredDevices.length === 0) {
          return null;
        }

        // Only one device - no next device
        if (filteredDevices.length === 1) {
          return null;
        }

        const currentIndex = filteredDevices.findIndex(d => d.serialNumber === selectedDevice.serialNumber);


        if (currentIndex === -1) {
          return null;
        }

        const nextIndex = currentIndex + 1;

        // Circular navigation: if at last device, loop back to first
        if (nextIndex >= filteredDevices.length) {
          const firstDevice = filteredDevices[0];
          return firstDevice;
        }

        const nextDevice = filteredDevices[nextIndex];

        return nextDevice;
      },

      // Get previous device in filtered list
      getPreviousDevice: () => {
        const { selectedDevice } = get();
        const filteredDevices = get().getFilteredDevices();

        if (!selectedDevice || filteredDevices.length === 0) return null;

        const currentIndex = filteredDevices.findIndex(d => d.serialNumber === selectedDevice.serialNumber);

        if (currentIndex === -1) return null; // Current device not in filtered list

        const previousIndex = currentIndex - 1;

        return previousIndex >= 0 ? filteredDevices[previousIndex] : null;
      },

      // Background sync thread (maps to C++ m_pFreshTree)
      startSync: (intervalMs: number = 60000) => {
        const interval = window.setInterval(() => {
          get().fetchDevices();
        }, intervalMs);

        set({
          isSyncing: true,
          syncInterval: interval,
        });
      },

      // Stop background sync
      stopSync: () => {
        const { syncInterval } = get();
        if (syncInterval !== null) {
          window.clearInterval(syncInterval);
          set({ isSyncing: false, syncInterval: null });
        }
      },

      // Start status monitoring (maps to C++ m_pCheck_net_device_online thread)
      startStatusMonitor: (intervalMs: number = 30000) => {
        const interval = window.setInterval(() => {
          const { devices } = get();
          devices.forEach((device) => {
            get().checkDeviceStatus(device.serialNumber);
          });
        }, intervalMs);

        set({ statusMonitorInterval: interval });
      },

      // Stop status monitoring
      stopStatusMonitor: () => {
        const { statusMonitorInterval } = get();
        if (statusMonitorInterval !== null) {
          window.clearInterval(statusMonitorInterval);
          set({ statusMonitorInterval: null });
        }
      },

      // Error handling
      setError: (error: string | null) => set({ error }),
      clearError: () => set({ error: null }),

      // View Mode actions
      setViewMode: (mode: 'equipment' | 'projectPoint') => {
        localStorage.setItem('t3000-tree-view-mode', mode);
        set({ viewMode: mode });

        // Fetch the project tree only once; switching afterwards reuses the cache.
        if (mode === 'projectPoint' && !get().projectTreeData) {
          get().fetchProjectPointTree();
        }
      },

      fetchProjectPointTree: async () => {
        // Guard against concurrent calls return early if already fetching
        const { projectTreeLoading } = get();
        if (projectTreeLoading) return;

        set({ projectTreeLoading: true, projectTreeError: null });
        try {
          const response = await fetch(`${API_BASE_URL}/api/t3_device/tree/project-view`);
          if (!response.ok) {
            throw new Error('Failed to fetch project point tree');
          }
          const data = await response.json();
          set({
            projectTreeData: data,
            projectTreeLoading: false,
          });
        } catch (error) {
          const errorMessage = error instanceof Error ? error.message : 'Failed to fetch project point tree';
          set({
            projectTreeError: errorMessage,
            projectTreeLoading: false,
          });
          useStatusBarStore.getState().setMessage(errorMessage, 'error');
        }
      },

      fetchDeviceCapacity: async (serialNumber: string) => {
        try {
          const response = await fetch(`${API_BASE_URL}/api/t3_device/devices/${serialNumber}/capacity`);
          if (!response.ok) {
            throw new Error('Failed to fetch device capacity');
          }
          const data = await response.json();
          const { deviceCapacities } = get();
          deviceCapacities.set(serialNumber, data);
          set({ deviceCapacities: new Map(deviceCapacities) });
        } catch (error) {
          LogUtil.Error('Error fetching device capacity:', error);
        }
      },
    }),
    { name: 'DeviceTreeStore' }
  )
);

export default useDeviceTreeStore;