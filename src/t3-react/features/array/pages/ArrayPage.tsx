/**
 * Arrays Page - desktop parity
 *
 * Mirrors the desktop ARRAY window (C++ CBacnetArray.cpp):
 * - 16 fixed rows (C++ BAC_ARRAY_ITEM_COUNT): Item | Array Name | Length | Value
 * - Array Name = C++ label (max 9 chars, stored upper-case)
 * - Length = C++ array_size (0-65535)
 * - Double-click Array Name / Length to edit. Writes go to the device through
 *   PUT /api/t3_device/arrays/:serial/:index (Action 16, entryType 11 = ENUM_ARRAY),
 *   which also stores the row in the ARRAYS table.
 * - Refresh reads the 16 records with Action 17 (entryType 11) and saves them.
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
  Spinner,
  Text,
  Tooltip,
} from '@fluentui/react-components';
import {
  ArrowClockwiseRegular,
  SearchRegular,
  ErrorCircleRegular,
  InfoRegular,
  SaveRegular,
} from '@fluentui/react-icons';
import { useDeviceTreeStore } from '../../devices/store/deviceTreeStore';
import { API_BASE_URL } from '@t3-react/config/constants';
import { PanelDataRefreshService } from '@t3-react/shared/services/panelDataRefreshService';
import styles from './ArrayPage.module.css';
import { useRegisterCsvHandlers } from '@t3-react/shared/context/CsvOperationsContext';
import { exportToCsv, parseCsvFile, mapCsvToObjects } from '@t3-react/shared/utils/csvUtils';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import LogUtil from '@hvac/Util/LogUtil';

// C++ global_define.h / ud_str.h constants
const ARRAY_ITEM_COUNT = 16;     // BAC_ARRAY_ITEM_COUNT
const ARRAY_NAME_LENGTH = 9;     // STR_ARRAY_NAME_LENGTH
const ARRAY_SIZE_MAX = 65535;    // uint16 array_size

interface ArrayPoint {
  serialNumber: number;
  index: number;        // 0-based row the panel uses (C++ entry_index)
  arrayId: string;      // AR1..AR16
  label: string;        // Array Name
  arraySize: string;    // Length
}

type ArrayField = 'label' | 'arraySize';

const emptyRow = (serialNumber: number, index: number): ArrayPoint => ({
  serialNumber,
  index,
  arrayId: `AR${index + 1}`,
  label: '',
  arraySize: '',
});

/** ARRAYS row (SQLite column names) -> page model. */
const rowToArray = (row: any, position: number): ArrayPoint => {
  const rawIndex = row.Array_Index ?? row.arrayIndex ?? row.array_index ?? row.index ?? position;
  const parsedIndex = Number(rawIndex);
  const index = Number.isFinite(parsedIndex) ? parsedIndex : position;
  const arrayId = String(row.Array_ID ?? row.arrayId ?? `AR${index + 1}`);
  const sizeRaw = row.Array_Size ?? row.arraySize ?? row.array_size;
  return {
    serialNumber: Number(row.SerialNumber ?? row.serialNumber ?? 0),
    index,
    arrayId,
    label: String(row.Label ?? row.label ?? ''),
    arraySize: sizeRaw != null && sizeRaw !== '' ? String(sizeRaw) : '',
  };
};

const mergeArrayRows = (rows: ArrayPoint[], serialNumber: number): ArrayPoint[] => {
  const slots = Array.from({ length: ARRAY_ITEM_COUNT }, (_, index) => emptyRow(serialNumber, index));
  for (const row of rows) {
    if (row.index >= 0 && row.index < ARRAY_ITEM_COUNT) {
      slots[row.index] = { ...row, serialNumber };
    }
  }
  return slots;
};

const ArrayPage: React.FC = () => {
  const { selectedDevice, selectDevice, getFilteredDevices } = useDeviceTreeStore();

  const [arrays, setArrays] = useState<ArrayPoint[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [editingCell, setEditingCell] = useState<{ index: number; field: ArrayField } | null>(null);
  const [editValue, setEditValue] = useState('');
  const [savingCell, setSavingCell] = useState(false);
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

  // Fetch arrays for the selected device
  const fetchArrays = useCallback(async () => {
    if (!selectedDevice) {
      setArrays([]);
      return;
    }

    setLoading(true);
    setError(null);

    try {
      const response = await fetch(
        `${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/table/ARRAYS`
      );

      if (!response.ok) {
        throw new Error(`Failed to fetch arrays: ${response.statusText}`);
      }

      const result = await response.json();
      const rows: any[] = result.data || [];
      const mapped = rows.map((row, position) => ({
        ...rowToArray(row, position),
        serialNumber: selectedDevice.serialNumber,
      }));
      setArrays(mergeArrayRows(mapped, selectedDevice.serialNumber));
    } catch (err) {
      const errorMessage = err instanceof Error ? err.message : 'Failed to load arrays';
      setError(errorMessage);
      LogUtil.Error('Error fetching arrays:', err);
      // DON'T clear arrays on database fetch error - preserve what we have
    } finally {
      setLoading(false);
      setDbChecked(true);
    }
  }, [selectedDevice]);

  useEffect(() => {
    fetchArrays();
  }, [fetchArrays]);

  // Reset auto-refresh state when device changes
  useEffect(() => {
    setAutoRefreshed(false);
    setDbChecked(false);
    setStatus(null);
  }, [selectedDevice?.serialNumber]);

  // Auto-refresh once per device - only when the database has no array rows yet
  useEffect(() => {
    if (!dbChecked || loading || !selectedDevice || autoRefreshed) return;
    if (deviceRefreshedRef.current === selectedDevice.serialNumber) return;

    const checkAndRefresh = async () => {
      deviceRefreshedRef.current = selectedDevice.serialNumber;

      if (arrays.some(row => row.label || row.arraySize)) {
        setAutoRefreshed(true);
        return;
      }

      try {
        await PanelDataRefreshService.refreshAllArrays(selectedDevice.serialNumber);
        await fetchArrays();
        setAutoRefreshed(true);
      } catch (err) {
        LogUtil.Error('Auto-refresh failed:', err);
      }
    };

    checkAndRefresh();
  }, [dbChecked, loading, selectedDevice, autoRefreshed, fetchArrays, arrays]);

  // Refresh from device (manual toolbar button)
  const handleRefreshFromDevice = async () => {
    if (!selectedDevice) return;
    setRefreshing(true);
    setError(null);
    setStatus(null);

    try {
      await PanelDataRefreshService.refreshAllArrays(selectedDevice.serialNumber);
      await fetchArrays();
    } catch (err) {
      LogUtil.Error('Refresh from device failed:', err);
      setError(err instanceof Error ? err.message : 'Failed to refresh from device');
    } finally {
      setRefreshing(false);
    }
  };

  usePageRefresh(handleRefreshFromDevice);

  // Display the fixed 16-row grid, with optional search filtering
  const displayArrays = useMemo(() => {
    const rows = mergeArrayRows(arrays, serialNumber);
    const query = searchQuery.trim().toLowerCase();
    if (!query) return rows;

    return rows.filter(row =>
      String(row.index + 1).includes(query) ||
      row.label.toLowerCase().includes(query) ||
      row.arraySize.toLowerCase().includes(query)
    );
  }, [arrays, serialNumber, searchQuery]);

  // ---------------------------------------------------------------- writes

  /** One change: optimistic UI, then PUT /arrays/:serial/:index (Action 16 + ARRAYS row). */
  const applyArrayChange = async (array: ArrayPoint, patch: Partial<ArrayPoint>, note: string) => {
    if (!selectedDevice) return;
    const updated = { ...array, ...patch };
    const before = arrays;
    const payload: Record<string, unknown> = {};
    if (patch.label !== undefined) payload.label = patch.label;
    if (patch.arraySize !== undefined) payload.arraySize = Number(patch.arraySize || 0);

    setSavingCell(true);
    setError(null);
    setStatus(null);
    setArrays(before.map(row => (row.index === updated.index ? updated : row)));

    try {
      const response = await fetch(
        `${API_BASE_URL}/api/t3_device/arrays/${selectedDevice.serialNumber}/${updated.index}`,
        {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(payload),
        }
      );

      if (!response.ok) {
        const errorText = await response.text();
        throw new Error(`Array update failed: ${response.status}: ${errorText}`);
      }

      setStatus(`${updated.arrayId}: ${note} written to the device`);
    } catch (err) {
      LogUtil.Error('Failed to update array:', err);
      setArrays(before);
      setError(err instanceof Error ? err.message : 'Failed to update array');
    } finally {
      setSavingCell(false);
    }
  };

  // Inline edit (double-click -> input + Save)
  const startEdit = (array: ArrayPoint, field: ArrayField) => {
    setEditingCell({ index: array.index, field });
    setEditValue(array[field] ?? '');
  };

  const commitEdit = async () => {
    const cell = editingCell;
    if (!cell) return;
    setEditingCell(null);

    const array = arrays.find(row => row.index === cell.index);
    if (!array) return;
    const field = cell.field;
    const raw = editValue;

    if (field === 'label') {
      const next = raw.trim().toUpperCase();
      if (next.length > ARRAY_NAME_LENGTH) {
        setError(`Array Name can not be longer than ${ARRAY_NAME_LENGTH} characters`);
        return;
      }
      if (next === (array.label ?? '')) return;
      await applyArrayChange(array, { label: next }, 'Array Name');
      return;
    }

    const next = raw.trim();
    if (!/^\d+$/.test(next)) {
      setError(`Length must be a value between 0 - ${ARRAY_SIZE_MAX}`);
      return;
    }
    const size = Number(next);
    if (size < 0 || size > ARRAY_SIZE_MAX) {
      setError(`Length must be a value between 0 - ${ARRAY_SIZE_MAX}`);
      return;
    }
    if (String(size) === (array.arraySize ?? '')) return;
    await applyArrayChange(array, { arraySize: String(size) }, `Length = ${size}`);
  };

  const handleEditKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      void commitEdit();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      setEditingCell(null);
    }
  };

  // ---------------------------------------------------------------- CSV

  const handleExport = () => {
    if (arrays.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<ArrayPoint>[] = [
      { header: 'Item', accessor: a => String(a.index + 1) },
      { header: 'Array Name', accessor: a => a.label },
      { header: 'Length', accessor: a => a.arraySize },
      { header: 'Value', accessor: () => '' },
    ];
    exportToCsv(arrays, csvColumns, `arrays_${selectedDevice?.serialNumber || 'export'}.csv`);
  };

  const handleImport = async (file: File) => {
    const { headers, rows } = await parseCsvFile(file);
    if (rows.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<ArrayPoint>[] = [
      { header: 'Item', accessor: a => String(a.index + 1) },
      { header: 'Array Name', accessor: a => a.label, setter: (a, v) => { a.label = v; } },
      { header: 'Length', accessor: a => a.arraySize, setter: (a, v) => { a.arraySize = v; } },
    ];
    const imported = mapCsvToObjects(headers, rows, csvColumns, () => emptyRow(serialNumber, 0));
    setArrays(imported.map((row, position) => ({ ...row, index: position, arrayId: `AR${position + 1}` })));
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

  // Inline edit cell (same shape as SchedulesPage / HolidaysPage renderTextCell)
  const renderEditCell = (item: ArrayPoint, field: ArrayField) => {
    const isEditing = editingCell?.index === item.index && editingCell?.field === field;
    const value = item[field] ?? '';
    const isNumeric = field === 'arraySize';

    return (
      <TableCellLayout>
        {isEditing ? (
          <div className={styles.editInputContainer}>
            <input
              type="text"
              className={`${styles.editInput} ${styles.flex1}`}
              value={editValue}
              onChange={(e) => setEditValue(e.target.value)}
              onBlur={() => void commitEdit()}
              onKeyDown={handleEditKeyDown}
              autoFocus
              disabled={savingCell}
              maxLength={field === 'label' ? ARRAY_NAME_LENGTH : 5}
              inputMode={isNumeric ? 'numeric' : undefined}
              placeholder={field === 'label' ? 'Array Name' : 'Length'}
              aria-label={field === 'label' ? 'Edit array name' : 'Edit length'}
            />
            <button
              onClick={(e) => {
                e.stopPropagation();
                void commitEdit();
              }}
              disabled={savingCell}
              className={styles.saveButton}
              title="Save"
            >
              <SaveRegular className={styles.iconMedium} />
            </button>
          </div>
        ) : (
          <div
            className={styles.editableCell}
            onDoubleClick={() => startEdit(item, field)}
            title="Double-click to edit"
          >
            <Text size={200} weight="regular">{value || '\u00A0'}</Text>
          </div>
        )}
      </TableCellLayout>
    );
  };

  // Column definitions mirroring the desktop ARRAY window (CBacnetArray.cpp):
  // Item | Array Name | Length | Value (read-only)
  const columns: TableColumnDefinition<ArrayPoint>[] = [
    createTableColumn<ArrayPoint>({
      columnId: 'item',
      compare: (a, b) => a.index - b.index,
      renderHeaderCell: () => <span>Item</span>,
      renderCell: (item) => (
        <TableCellLayout>
          <span>{item.index + 1}</span>
        </TableCellLayout>
      ),
    }),
    createTableColumn<ArrayPoint>({
      columnId: 'label',
      compare: (a, b) => a.label.localeCompare(b.label),
      renderHeaderCell: () => <span>Array Name</span>,
      renderCell: (item) => renderEditCell(item, 'label'),
    }),
    createTableColumn<ArrayPoint>({
      columnId: 'arraySize',
      compare: (a, b) => Number(a.arraySize || 0) - Number(b.arraySize || 0),
      renderHeaderCell: () => <span>Length</span>,
      renderCell: (item) => renderEditCell(item, 'arraySize'),
    }),
    createTableColumn<ArrayPoint>({
      columnId: 'value',
      renderHeaderCell: () => <span>Value</span>,
      renderCell: () => (
        <TableCellLayout>
          <Text size={200} weight="regular">{'\u00A0'}</Text>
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
                  ERROR / STATUS MESSAGES
                  ======================================== */}
              {error && (
                <div className={styles.errorMessage}>
                  <ErrorCircleRegular className={styles.iconError} />
                  <Text className={styles.textError}>{error}</Text>
                </div>
              )}
              {status && !error && (
                <div className={styles.successMessage}>
                  <Text size={200}>{status}</Text>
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
                      placeholder="Search arrays..."
                      value={searchQuery}
                      onChange={handleSearchChange}
                      spellCheck="false"
                      role="searchbox"
                      aria-label="Search arrays"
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
                    content={`Showing arrays for ${selectedDevice.nameShowOnTree} (SN: ${selectedDevice.serialNumber}). This table displays the 16 array records read from the device.`}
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
                {loading && arrays.length === 0 && (
                  <div className={styles.loadingBar}>
                    <Spinner size="tiny" />
                    <Text size={200} weight="regular">Loading arrays...</Text>
                  </div>
                )}

                {/* No Device Selected */}
                {!selectedDevice && !loading && (
                  <div className={styles.noData}>
                    <div style={{ textAlign: 'center' }}>
                      <Text size={400} weight="semibold">No device selected</Text>
                      <br />
                      <Text size={200}>Please select a device from the tree to view arrays</Text>
                    </div>
                  </div>
                )}

                {/* Data Grid - Always show with header (even when there's an error) */}
                {selectedDevice && !loading && (
                  <DataGrid
                    key={sortKey}
                    items={displayArrays}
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
                    <DataGridBody<ArrayPoint>>
                      {({ item, rowId }) => (
                        <DataGridRow<ArrayPoint> key={rowId}>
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

export default ArrayPage;