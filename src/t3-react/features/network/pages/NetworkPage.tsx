/**
 * Network Page - desktop parity
 *
 * Mirrors the desktop Network Point window (C++ CBacnetRemotePoint / BacnetRemotePoint.cpp):
 * - 128 fixed rows (C++ BAC_REMOTE_POINT_COUNT, read with READ_REMOTE_POINT)
 * - Columns: Item | Main Panel | Device ID | Point number | Object instance |
 *            Type | Value | Status | Description | Last Contact
 * - Read-only, like the desktop dialog.
 * - Refresh reads the 128 records with Action 17 (entryType 40 = READ_REMOTE_POINT) and
 *   stores them in the REMOTE_POINTS table; the grid renders the stored rows.
 */

import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  DataGrid,
  DataGridBody,
  DataGridRow,
  DataGridHeader,
  DataGridHeaderCell,
  DataGridCell,
  TableCellLayout,
  TableColumnDefinition,
  createTableColumn,
  Badge,
  Spinner,
  Text,
  Tooltip,
} from '@fluentui/react-components';
import {
  ArrowClockwiseRegular,
  SearchRegular,
  ErrorCircleRegular,
  InfoRegular,
} from '@fluentui/react-icons';
import { useDeviceTreeStore } from '../../devices/store/deviceTreeStore';
import { API_BASE_URL } from '@t3-react/config/constants';
import { PanelDataRefreshService } from '@t3-react/shared/services/panelDataRefreshService';
import styles from './NetworkPage.module.css';
import { useRegisterCsvHandlers } from '@t3-react/shared/context/CsvOperationsContext';
import { exportToCsv, parseCsvFile, mapCsvToObjects } from '@t3-react/shared/utils/csvUtils';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import LogUtil from '@hvac/Util/LogUtil';

// C++ global_define.h / ud_str.h constants (values are the 1-based t_type the
// desktop Network Point window switches on: BAC_xxx + 1).
const REMOTE_POINT_COUNT = 128;     // BAC_REMOTE_POINT_COUNT
const ADDRESS_TABLE_COUNT = 2000;   // sizeof(TSTAT_5ABCDFG_LED_ADDRESS) / sizeof(AddressMap)
const MB_REG_TYPE = 27;             // MB_REG + 1
const NO_DESCRIPTION_TYPES = [24, 25, 26]; // COIL_REG + 1, DIS_INPUT_REG + 1, INPUT_REG + 1
const FLOAT_TYPES = [33, 34, 35, 36, 37, 38, 39, 40]; // MB_REG_FLOAT_*, MB_INPUT_FLOAT_*

const POINT_TYPE_NAMES: Record<number, string> = {
  1: 'OUT',
  2: 'IN',
  3: 'VAR',
  21: 'BI',
  22: 'BV',
  23: 'MSV',
  24: 'COIL_REG',
  25: 'DIS_INPUT_REG',
  26: 'INPUT_REG',
  27: 'MB_REG',
  28: 'AV',
  29: 'AI',
  30: 'AO',
  31: 'BO',
  33: 'MB_REG_FLOAT_ABCD',
  34: 'MB_REG_FLOAT_CDAB',
  35: 'MB_REG_FLOAT_BADC',
  36: 'MB_REG_FLOAT_DCBA',
  37: 'MB_INPUT_FLOAT_ABCD',
  38: 'MB_INPUT_FLOAT_CDAB',
  39: 'MB_INPUT_FLOAT_BADC',
  40: 'MB_INPUT_FLOAT_DCBA',
};

interface RemotePointRow {
  serialNumber: number;
  index: number;          // 0-based row the panel uses (C++ entry_index)
  remoteId: string;       // REM1..REM128
  blank: boolean;         // desktop leaves the whole row empty
  mainPanel: string;      // C++ point.panel
  deviceId: string;       // C++ point.sub_panel
  pointNumber: string;    // register number (dev_reg)
  objectInstance: string;
  typeName: string;
  value: string;
  status: string;         // "OK" / "-"
  description: string;
  timeRemaining: string;  // "Last Contact"
}

const emptyRow = (serialNumber: number, index: number): RemotePointRow => ({
  serialNumber,
  index,
  remoteId: `REM${index + 1}`,
  blank: true,
  mainPanel: '',
  deviceId: '',
  pointNumber: '',
  objectInstance: '',
  typeName: '',
  value: '',
  status: '',
  description: '',
  timeRemaining: '',
});

/** Same value text as the desktop: "-" when the sub-device is off line, 3 decimals for the float types. */
const formatValue = (pointValue: number, pointType: number, deviceOnline: boolean): string => {
  if (!deviceOnline) return '-';
  if (FLOAT_TYPES.includes(pointType)) return (pointValue / 1000).toFixed(3);
  return String(Math.trunc(pointValue / 1000));
};

const isBlankRow = (pointType: number, pointPanel: number, subPanel: number, pointNumber: number): boolean => {
  if (subPanel === 0 && pointPanel === 0) return true;
  if (!NO_DESCRIPTION_TYPES.includes(pointType) && pointNumber >= ADDRESS_TABLE_COUNT && pointType !== MB_REG_TYPE) {
    return true;
  }
  return false;
};

/** REMOTE_POINTS row (SQLite column names) -> page model. */
const rowToRemotePoint = (row: any, position: number): RemotePointRow => {
  const rawIndex = row.Remote_Index ?? row.remoteIndex ?? row.remote_index ?? position;
  const parsedIndex = Number(rawIndex);
  const index = Number.isFinite(parsedIndex) ? parsedIndex : position;
  const remoteId = String(row.Remote_ID ?? row.remoteId ?? `REM${index + 1}`);

  const pointType = Number(row.Point_Type ?? row.pointType ?? 0);
  const pointPanel = Number(row.Point_Panel ?? row.pointPanel ?? 0);
  const subPanel = Number(row.Sub_Panel ?? row.subPanel ?? 0);
  const pointNumber = Number(row.Point_Number ?? row.pointNumber ?? 0);
  const deviceOnline = Number(row.Device_Online ?? row.deviceOnline ?? 0) !== 0;
  const pointValue = Number(row.Point_Value ?? row.pointValue ?? 0);
  const objectInstance = Number(row.Object_Instance ?? row.objectInstance ?? 0);
  const timeRemaining = row.Time_Remaining ?? row.timeRemaining ?? 0;

  const blank = isBlankRow(pointType, pointPanel, subPanel, pointNumber);

  return {
    serialNumber: Number(row.SerialNumber ?? row.serialNumber ?? 0),
    index,
    remoteId,
    blank,
    mainPanel: blank ? '' : String(pointPanel),
    deviceId: blank ? '' : String(subPanel),
    pointNumber: blank ? '' : String(pointNumber),
    objectInstance: blank || objectInstance === 0 ? '' : String(objectInstance),
    typeName: blank ? '' : (POINT_TYPE_NAMES[pointType] ?? ''),
    value: blank ? '' : formatValue(pointValue, pointType, deviceOnline),
    status: blank ? '' : (deviceOnline ? 'OK' : '-'),
    description: blank ? '' : String(row.Description ?? row.description ?? ''),
    timeRemaining: blank ? '' : String(timeRemaining),
  };
};

const mergeRemoteRows = (rows: RemotePointRow[], serialNumber: number): RemotePointRow[] => {
  const slots = Array.from({ length: REMOTE_POINT_COUNT }, (_, index) => emptyRow(serialNumber, index));
  for (const row of rows) {
    if (row.index >= 0 && row.index < REMOTE_POINT_COUNT) {
      slots[row.index] = { ...row, serialNumber };
    }
  }
  return slots;
};

export const NetworkPage: React.FC = () => {
  const { selectedDevice, selectDevice, getFilteredDevices } = useDeviceTreeStore();

  const [points, setPoints] = useState<RemotePointRow[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [sortState, setSortState] = useState<{ sortColumn: string; sortDirection: 'ascending' | 'descending' } | undefined>();
  const [sortKey, setSortKey] = useState(0);
  const prevSortRef = useRef<{ sortColumn: string; sortDirection: string } | undefined>();
  const [autoRefreshed, setAutoRefreshed] = useState(false);
  const [dbChecked, setDbChecked] = useState(false);
  const deviceRefreshedRef = useRef<number | null>(null);

  const serialNumber = selectedDevice?.serialNumber || 0;

  // Auto-select first device on page load if no device is selected
  useEffect(() => {
    if (!selectedDevice) {
      const devices = getFilteredDevices();
      if (devices.length > 0) {
        selectDevice(devices[0]);
      }
    }
  }, [selectedDevice, getFilteredDevices, selectDevice]);

  // Fetch the stored remote points for the selected device
  const fetchPoints = useCallback(async () => {
    if (!selectedDevice) {
      setPoints([]);
      return;
    }

    setLoading(true);
    setError(null);

    try {
      const response = await fetch(
        `${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/table/REMOTE_POINTS`
      );

      if (!response.ok) {
        throw new Error(`Failed to fetch network points: ${response.statusText}`);
      }

      const result = await response.json();
      const rows: any[] = result.data || [];
      const mapped = rows.map((row, position) => ({
        ...rowToRemotePoint(row, position),
        serialNumber: selectedDevice.serialNumber,
      }));
      setPoints(mergeRemoteRows(mapped, selectedDevice.serialNumber));
    } catch (err) {
      const errorMessage = err instanceof Error ? err.message : 'Failed to load network points';
      setError(errorMessage);
      LogUtil.Error('Error fetching network points:', err);
      // DON'T clear points on database fetch error - preserve what we have
    } finally {
      setLoading(false);
      setDbChecked(true);
    }
  }, [selectedDevice]);

  useEffect(() => {
    fetchPoints();
  }, [fetchPoints]);

  // Reset auto-refresh state when device changes
  useEffect(() => {
    setAutoRefreshed(false);
    setDbChecked(false);
  }, [selectedDevice?.serialNumber]);

  // Auto-refresh once per device - only when the database has no rows yet
  useEffect(() => {
    if (!dbChecked || loading || !selectedDevice || autoRefreshed) return;
    if (deviceRefreshedRef.current === selectedDevice.serialNumber) return;

    const checkAndRefresh = async () => {
      deviceRefreshedRef.current = selectedDevice.serialNumber;

      if (points.some(row => !row.blank)) {
        setAutoRefreshed(true);
        return;
      }

      try {
        await PanelDataRefreshService.refreshAllRemotePoints(selectedDevice.serialNumber);
        await fetchPoints();
        setAutoRefreshed(true);
      } catch (err) {
        LogUtil.Error('Auto-refresh failed:', err);
      }
    };

    checkAndRefresh();
  }, [dbChecked, loading, selectedDevice, autoRefreshed, fetchPoints, points]);

  // Refresh from device (manual toolbar button)
  const handleRefreshFromDevice = async () => {
    if (!selectedDevice) return;
    setRefreshing(true);
    setError(null);

    try {
      await PanelDataRefreshService.refreshAllRemotePoints(selectedDevice.serialNumber);
      await fetchPoints();
    } catch (err) {
      LogUtil.Error('Refresh from device failed:', err);
      setError(err instanceof Error ? err.message : 'Failed to refresh from device');
    } finally {
      setRefreshing(false);
    }
  };

  usePageRefresh(handleRefreshFromDevice);

  // Display the fixed 128-row grid, with optional search filtering
  const displayPoints = useMemo(() => {
    const rows = mergeRemoteRows(points, serialNumber);
    const query = searchQuery.trim().toLowerCase();
    if (!query) return rows;

    return rows.filter(row =>
      !row.blank && (
        String(row.index + 1).includes(query) ||
        row.mainPanel.toLowerCase().includes(query) ||
        row.deviceId.toLowerCase().includes(query) ||
        row.pointNumber.toLowerCase().includes(query) ||
        row.objectInstance.toLowerCase().includes(query) ||
        row.typeName.toLowerCase().includes(query) ||
        row.value.toLowerCase().includes(query) ||
        row.status.toLowerCase().includes(query) ||
        row.description.toLowerCase().includes(query)
      )
    );
  }, [points, serialNumber, searchQuery]);

  const handleExport = () => {
    const populated = points.filter(row => !row.blank);
    if (populated.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<RemotePointRow>[] = [
      { header: 'Item', accessor: r => String(r.index + 1) },
      { header: 'Main Panel', accessor: r => r.mainPanel },
      { header: 'Device ID', accessor: r => r.deviceId },
      { header: 'Point number', accessor: r => r.pointNumber },
      { header: 'Object instance', accessor: r => r.objectInstance },
      { header: 'Type', accessor: r => r.typeName },
      { header: 'Value', accessor: r => r.value },
      { header: 'Status', accessor: r => r.status },
      { header: 'Description', accessor: r => r.description },
      { header: 'Last Contact', accessor: r => r.timeRemaining },
    ];
    exportToCsv(populated, csvColumns, `network_points_${selectedDevice?.serialNumber || 'export'}.csv`);
  };

  const handleImport = async (file: File) => {
    const { headers, rows } = await parseCsvFile(file);
    if (rows.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<RemotePointRow>[] = [
      { header: 'Item', accessor: r => String(r.index + 1), setter: (r, v) => { r.index = (parseInt(v) || 1) - 1; } },
      { header: 'Main Panel', accessor: r => r.mainPanel, setter: (r, v) => { r.mainPanel = v; } },
      { header: 'Device ID', accessor: r => r.deviceId, setter: (r, v) => { r.deviceId = v; } },
      { header: 'Point number', accessor: r => r.pointNumber, setter: (r, v) => { r.pointNumber = v; } },
      { header: 'Object instance', accessor: r => r.objectInstance, setter: (r, v) => { r.objectInstance = v; } },
      { header: 'Type', accessor: r => r.typeName, setter: (r, v) => { r.typeName = v; } },
      { header: 'Value', accessor: r => r.value, setter: (r, v) => { r.value = v; } },
      { header: 'Status', accessor: r => r.status, setter: (r, v) => { r.status = v; } },
      { header: 'Description', accessor: r => r.description, setter: (r, v) => { r.description = v; } },
      { header: 'Last Contact', accessor: r => r.timeRemaining, setter: (r, v) => { r.timeRemaining = v; } },
    ];
    const imported = mapCsvToObjects(headers, rows, csvColumns, () => emptyRow(serialNumber, 0));
    setPoints(imported.map((row, position) => ({ ...row, index: position, remoteId: `REM${position + 1}`, blank: false })));
  };

  // Register CSV export/import handlers with global context (Tools menu)
  useRegisterCsvHandlers(handleExport, handleImport);

  const handleSearchChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    setSearchQuery(e.target.value);
  };

  const handleSortChange = (_e: any, newState: any) => {
    const prev = prevSortRef.current;
    prevSortRef.current = newState;
    if (prev?.sortColumn === newState.sortColumn && prev?.sortDirection === 'descending' && newState.sortDirection === 'ascending') {
      setSortState(undefined);
      setSortKey(k => k + 1);
    } else {
      setSortState(newState);
    }
  };

  // Column definitions mirroring the desktop Network Point window (BacnetRemotePoint.cpp):
  // Item | Main Panel | Device ID | Point number | Object instance | Type | Value |
  // Status | Description | Last Contact
  const columns: TableColumnDefinition<RemotePointRow>[] = [
    createTableColumn<RemotePointRow>({
      columnId: 'item',
      compare: (a, b) => a.index - b.index,
      renderHeaderCell: () => <span>Item</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <span>{item.index + 1}</span>
        </TableCellLayout>
      ),
    }),
    createTableColumn<RemotePointRow>({
      columnId: 'mainPanel',
      compare: (a, b) => Number(a.mainPanel || 0) - Number(b.mainPanel || 0),
      renderHeaderCell: () => <span>Main Panel</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <Text size={200} weight="regular">{item.mainPanel || '\u00A0'}</Text>
        </TableCellLayout>
      ),
    }),
    createTableColumn<RemotePointRow>({
      columnId: 'deviceId',
      compare: (a, b) => Number(a.deviceId || 0) - Number(b.deviceId || 0),
      renderHeaderCell: () => <span>Device ID</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <Text size={200} weight="regular">{item.deviceId || '\u00A0'}</Text>
        </TableCellLayout>
      ),
    }),
    createTableColumn<RemotePointRow>({
      columnId: 'pointNumber',
      compare: (a, b) => Number(a.pointNumber || 0) - Number(b.pointNumber || 0),
      renderHeaderCell: () => <span>Point number</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <Text size={200} weight="regular">{item.pointNumber || '\u00A0'}</Text>
        </TableCellLayout>
      ),
    }),
    createTableColumn<RemotePointRow>({
      columnId: 'objectInstance',
      compare: (a, b) => Number(a.objectInstance || 0) - Number(b.objectInstance || 0),
      renderHeaderCell: () => <span>Object instance</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <Text size={200} weight="regular">{item.objectInstance || '\u00A0'}</Text>
        </TableCellLayout>
      ),
    }),
    createTableColumn<RemotePointRow>({
      columnId: 'typeName',
      compare: (a, b) => a.typeName.localeCompare(b.typeName),
      renderHeaderCell: () => <span>Type</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <Text size={200} weight="regular">{item.typeName || '\u00A0'}</Text>
        </TableCellLayout>
      ),
    }),
    createTableColumn<RemotePointRow>({
      columnId: 'value',
      renderHeaderCell: () => <span>Value</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <Text size={200} weight="regular">{item.value || '\u00A0'}</Text>
        </TableCellLayout>
      ),
    }),
    createTableColumn<RemotePointRow>({
      columnId: 'status',
      compare: (a, b) => a.status.localeCompare(b.status),
      renderHeaderCell: () => <span>Status</span>,
      renderCell: (item) => (
        <TableCellLayout>
          {item.status ? (
            <Badge appearance="filled" color={item.status === 'OK' ? 'success' : 'danger'}>
              {item.status}
            </Badge>
          ) : (
            <Text size={200} weight="regular">{'\u00A0'}</Text>
          )}
        </TableCellLayout>
      ),
    }),
    createTableColumn<RemotePointRow>({
      columnId: 'description',
      compare: (a, b) => a.description.localeCompare(b.description),
      renderHeaderCell: () => <span>Description</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <Text size={200} weight="regular">{item.description || '\u00A0'}</Text>
        </TableCellLayout>
      ),
    }),
    createTableColumn<RemotePointRow>({
      columnId: 'timeRemaining',
      compare: (a, b) => Number(a.timeRemaining || 0) - Number(b.timeRemaining || 0),
      renderHeaderCell: () => <span>Last Contact</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <Text size={200} weight="regular">{item.timeRemaining || '\u00A0'}</Text>
        </TableCellLayout>
      ),
    }),
  ];

  // ========================================
  // RENDER: Complete Azure Portal Blade Layout
  // ========================================

  return (
    <div className={styles.container}>
      {/* Blade Content Container */}
      <div className={styles.bladeContentContainer}>
        {/* Blade Content Wrapper */}
        <div className={styles.bladeContentWrapper}>
          {/* Blade Content */}
          <div className={styles.bladeContent}>
            {/* Part Content - Main Content Area */}
            <div className={styles.partContent}>

              {/* ========================================
                  ERROR MESSAGE
                  ======================================== */}
              {error && (
                <div className={styles.errorMessage}>
                  <ErrorCircleRegular className={styles.iconError} />
                  <Text className={styles.textError}>{error}</Text>
                </div>
              )}

              {/* ========================================
                  TOOLBAR - Azure Portal Command Bar
                  ======================================== */}
              {selectedDevice && (
              <>
              <div className={styles.toolbar}>
                <div className={styles.toolbarContainer}>
                  {/* Search Input Box */}
                  <div className={styles.searchInputWrapper}>
                    <SearchRegular className={styles.searchIcon} />
                    <input
                      className={styles.searchInput}
                      type="text"
                      placeholder="Search network points..."
                      value={searchQuery}
                      onChange={handleSearchChange}
                      spellCheck="false"
                      role="searchbox"
                      aria-label="Search network points"
                    />
                  </div>

                  {/* Refresh Button */}
                  <button
                    className={styles.toolbarButton}
                    onClick={handleRefreshFromDevice}
                    disabled={refreshing}
                    title="Refresh from Device"
                    aria-label="Refresh from Device"
                  >
                    <ArrowClockwiseRegular className={refreshing ? styles.rotating : ''} />
                    <span>{refreshing ? 'Refreshing...' : 'Refresh'}</span>
                  </button>

                  <div className={styles.toolbarSeparator} role="separator" />

                  {/* Info Button with Tooltip */}
                  <Tooltip
                    content={`Showing network points for ${selectedDevice.nameShowOnTree} (SN: ${selectedDevice.serialNumber}). This table lists the 128 remote points the controller polls from its sub-devices (desktop Network Point window).`}
                    relationship="description"
                  >
                    <button
                      className={`${styles.toolbarButton} ${styles.marginLeft8}`}
                      title="Information"
                      aria-label="Information about this page"
                    >
                      <InfoRegular />
                    </button>
                  </Tooltip>
                </div>
              </div>

              <div style={{ padding: '0' }}>
                <hr className={styles.overviewHr} />
              </div>
              </>
              )}

              {/* ========================================
                  DOCKING BODY - Main Content
                  ======================================== */}
              <div className={styles.dockingBody}>

                {/* Loading State */}
                {loading && points.length === 0 && (
                  <div className={styles.loadingBar}>
                    <Spinner size="tiny" />
                    <Text size={200} weight="regular">Loading network points...</Text>
                  </div>
                )}

                {/* No Device Selected */}
                {!selectedDevice && !loading && (
                  <div className={styles.noData}>
                    <div style={{ textAlign: 'center' }}>
                      <Text size={400} weight="semibold">No device selected</Text>
                      <br />
                      <Text size={200}>Please select a device from the tree to view network points</Text>
                    </div>
                  </div>
                )}

                {/* Data Grid - Always show with header (even when there's an error) */}
                {selectedDevice && !loading && (
                  <DataGrid
                    key={sortKey}
                    items={displayPoints}
                    columns={columns}
                    sortable
                    sortState={sortState}
                    onSortChange={handleSortChange}
                    resizableColumns
                    resizableColumnsOptions={{ autoFitColumns: false }}
                    style={{ width: '100%', border: '1px solid #d1d1d1', borderRadius: 0, backgroundColor: '#fff' }}
                  >
                    <DataGridHeader>
                      <DataGridRow>
                        {({ renderHeaderCell }) => (
                          <DataGridHeaderCell>{renderHeaderCell()}</DataGridHeaderCell>
                        )}
                      </DataGridRow>
                    </DataGridHeader>
                    <DataGridBody<RemotePointRow>>
                      {({ item, rowId }) => (
                        <DataGridRow<RemotePointRow> key={rowId}>
                          {({ renderCell }) => (
                            <DataGridCell>{renderCell(item)}</DataGridCell>
                          )}
                        </DataGridRow>
                      )}
                    </DataGridBody>
                  </DataGrid>
                )}

              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};

export default NetworkPage;
