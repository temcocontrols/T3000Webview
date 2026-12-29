/**
 * Schedules Page - Azure Portal Complete Sample
 *
 * Complete Azure Portal blade layout matching Inputs/Outputs/Variables/Programs pattern
 * Mirrors the desktop SCHEDULE dialog (BacnetWeeklyRoutine.cpp) column for column:
 * - Columns: Schedule, Full Label, Auto/Manual, Output, Holiday1, State1, Holiday2, State2, Label
 * - Auto/Manual toggle
 *
 * C++ Reference: T3000-Source/T3000/BacnetWeeklyRoutine.cpp
 * Rust Entity: api/src/entity/t3_device/schedules.rs
 */

import React, { useState, useEffect, useCallback, useRef } from 'react';
import {
  DataGrid,
  DataGridHeader,
  DataGridRow,
  DataGridHeaderCell,
  DataGridBody,
  DataGridCell,
  TableCellLayout,
  TableColumnDefinition,
  createTableColumn,
  Spinner,
  Text,
  Switch,
  Tooltip,
} from '@fluentui/react-components';
import { isAutoMode, autoManualCode } from '@t3-shared/utils/autoManual';
import {
  ArrowClockwiseRegular,
  SearchRegular,
  ErrorCircleRegular,
  InfoRegular,
} from '@fluentui/react-icons';
import { useDeviceTreeStore } from '../../devices/store/deviceTreeStore';
import { API_BASE_URL } from '@t3-react/config/constants';
import { PanelDataRefreshService } from '@t3-react/shared/services/panelDataRefreshService';
import styles from './SchedulesPage.module.css';
import { useRegisterCsvHandlers } from '@t3-react/shared/context/CsvOperationsContext';
import { exportToCsv, parseCsvFile, mapCsvToObjects } from '@t3-react/shared/utils/csvUtils';
import LogUtil from '@hvac/Util/LogUtil';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';

// Types based on Rust entity (schedules.rs) - GET /devices/:id/schedules returns camelCase
interface SchedulePoint {
  serialNumber: number;
  scheduleId?: string;
  description?: string;   // Full Label (C++ description)
  label?: string;
  autoManual?: string;
  outputField?: string;   // C++ value 0/1
  holiday1?: string;      // holiday label shown for override_1
  status1?: string;       // C++ override_1_value 0/1
  holiday2?: string;      // holiday label shown for override_2
  status2?: string;       // C++ override_2_value 0/1
}

/** C++ prints 0 as OFF and 1 as ON for Output / State1 / State2. */
const onOffText = (value?: string): string => {
  const text = String(value ?? '').trim().toLowerCase();
  return text === '1' || text === 'on' ? 'ON' : 'OFF';
};

/** C++ prints 0 as Auto and 1 as Manual. */
const autoManualText = (value?: string): string => {
  const isAuto = isAutoMode(value);
  if (isAuto === true) return 'Auto';
  if (isAuto === false) return 'Manual';
  return '';
};

export const SchedulesPage: React.FC = () => {
  // [DISABLED] Auto-switch-to-next-device on scroll — commented out for now.
  // const { selectedDevice, treeData, selectDevice, getNextDevice, getFilteredDevices } = useDeviceTreeStore();
  const { selectedDevice, selectDevice, getFilteredDevices } = useDeviceTreeStore();

  const [schedules, setSchedules] = useState<SchedulePoint[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [sortState, setSortState] = useState<{ sortColumn: string; sortDirection: 'ascending' | 'descending' } | undefined>();
  const [sortKey, setSortKey] = useState(0);
  const prevSortRef = React.useRef<{ sortColumn: string; sortDirection: string } | undefined>();
  const [autoRefreshed, setAutoRefreshed] = useState(false);
  const [dbChecked, setDbChecked] = useState(false);
  const deviceRefreshedRef = useRef<number | null>(null);
  const scrollContainerRef = useRef<HTMLDivElement>(null);
  // [DISABLED] Auto-switch-to-next-device on scroll — commented out for now.
  // const [isLoadingNextDevice, setIsLoadingNextDevice] = useState(false);
  // const isAtBottomRef = useRef(false);

  // Auto-select first device on page load if no device is selected
  useEffect(() => {
    if (!selectedDevice) {
      const devices = getFilteredDevices();
      if (devices.length > 0) {
        selectDevice(devices[0]);
      }
    }
  }, [selectedDevice, getFilteredDevices, selectDevice]);

  // Fetch schedules for selected device
  const fetchSchedules = useCallback(async () => {
    if (!selectedDevice) {
      setSchedules([]);
      return;
    }

    setLoading(true);
    setError(null);

    try {
      const response = await fetch(`${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/schedules`);

      if (!response.ok) {
        throw new Error(`HTTP error! status: ${response.status}`);
      }

      const result = await response.json();

      if (result.schedules && Array.isArray(result.schedules)) {
        setSchedules(result.schedules);
      } else {
        LogUtil.Warn('Unexpected response format:', result);
        setSchedules([]);
      }
    } catch (err) {
      LogUtil.Error('Error fetching schedules:', err);
      setError(err instanceof Error ? err.message : 'Failed to fetch schedules');
      // DON'T clear schedules on database fetch error - preserve what we have
    } finally {
      setLoading(false);
      setRefreshing(false);
      setDbChecked(true);
    }
  }, [selectedDevice]);

  useEffect(() => {
    fetchSchedules();
  }, [fetchSchedules]);

  // Reset auto-refresh state when device changes (don't clear data to avoid visual flash)
  useEffect(() => {
    setAutoRefreshed(false);
    setDbChecked(false);
  }, [selectedDevice?.serialNumber]);

  // Auto-refresh once per device - ONLY if database is empty after initial DB fetch
  useEffect(() => {
    if (!dbChecked || loading || !selectedDevice || autoRefreshed) return;
    if (deviceRefreshedRef.current === selectedDevice.serialNumber) return;

    const checkAndRefresh = async () => {
      deviceRefreshedRef.current = selectedDevice.serialNumber;

      // Check if database has schedule data
      if (schedules.length > 0) {
        setAutoRefreshed(true);
        return;
      }

      try {
        const serial = selectedDevice.serialNumber;
        await PanelDataRefreshService.refreshAllSchedules(serial);
        // Data already saved by service, just reload from database
        await fetchSchedules();
        setAutoRefreshed(true);
      } catch (err) {
        LogUtil.Error('Auto-refresh failed:', err);
      }
    };

    checkAndRefresh();
  }, [dbChecked, loading, selectedDevice, autoRefreshed, fetchSchedules, schedules.length]);

  // Refresh from device (Trigger #2 - Manual button)
  const handleRefreshFromDevice = async () => {
    if (!selectedDevice) return;
    setRefreshing(true);
    setError(null);

    try {
      const serial = selectedDevice.serialNumber;
      await PanelDataRefreshService.refreshAllSchedules(serial);
      // Data already saved by service, just reload from database
      await fetchSchedules();
    } catch (err) {
      LogUtil.Error('Refresh from device failed:', err);
      setError(err instanceof Error ? err.message : 'Failed to refresh from device');
    } finally {
      setRefreshing(false);
    }
  };

  usePageRefresh(handleRefreshFromDevice);

  // Export handler
  const handleExport = () => {
    if (schedules.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<SchedulePoint>[] = [
      { header: 'Schedule', accessor: s => s.scheduleId },
      { header: 'Full Label', accessor: s => s.description },
      { header: 'Auto/Manual', accessor: s => autoManualText(s.autoManual) },
      { header: 'Output', accessor: s => onOffText(s.outputField) },
      { header: 'Holiday1', accessor: s => s.holiday1 },
      { header: 'State1', accessor: s => onOffText(s.status1) },
      { header: 'Holiday2', accessor: s => s.holiday2 },
      { header: 'State2', accessor: s => onOffText(s.status2) },
      { header: 'Label', accessor: s => s.label },
    ];
    exportToCsv(schedules, csvColumns, `schedules_${selectedDevice?.serialNumber || 'export'}.csv`);
  };

  const handleImport = async (file: File) => {
    const { headers, rows } = await parseCsvFile(file);
    if (rows.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<SchedulePoint>[] = [
      { header: 'Schedule', accessor: s => s.scheduleId, setter: (s, v) => { s.scheduleId = v; } },
      { header: 'Full Label', accessor: s => s.description, setter: (s, v) => { s.description = v; } },
      { header: 'Auto/Manual', accessor: s => autoManualText(s.autoManual), setter: (s, v) => { s.autoManual = v; } },
      { header: 'Output', accessor: s => onOffText(s.outputField), setter: (s, v) => { s.outputField = v; } },
      { header: 'Holiday1', accessor: s => s.holiday1, setter: (s, v) => { s.holiday1 = v; } },
      { header: 'State1', accessor: s => onOffText(s.status1), setter: (s, v) => { s.status1 = v; } },
      { header: 'Holiday2', accessor: s => s.holiday2, setter: (s, v) => { s.holiday2 = v; } },
      { header: 'State2', accessor: s => onOffText(s.status2), setter: (s, v) => { s.status2 = v; } },
      { header: 'Label', accessor: s => s.label, setter: (s, v) => { s.label = v; } },
    ];
    const imported = mapCsvToObjects(headers, rows, csvColumns, () => ({ serialNumber: selectedDevice?.serialNumber || 0 } as SchedulePoint));
    setSchedules(imported);
  };

  // Register CSV export/import handlers with global context (Tools menu)
  useRegisterCsvHandlers(handleExport, handleImport);

  // Search handler
  const handleSearchChange = (event: React.ChangeEvent<HTMLInputElement>) => {
    setSearchQuery(event.target.value);
  };

  const handleSortChange = (_e: any, newState: { sortColumn: string; sortDirection: 'ascending' | 'descending' }) => {
    const prev = prevSortRef.current;
    prevSortRef.current = newState;
    if (prev?.sortColumn === newState.sortColumn && prev?.sortDirection === 'descending' && newState.sortDirection === 'ascending') {
      setSortState(undefined);
      setSortKey(k => k + 1);
    } else {
      setSortState(newState);
    }
  };

  // [DISABLED] Auto-scroll navigation handlers — commented out for now.
  /*
  const loadNextDevice = useCallback(() => {
    const nextDevice = getNextDevice();
    if (nextDevice) {
      setIsLoadingNextDevice(true);
      selectDevice(nextDevice);
      setTimeout(() => {
        setIsLoadingNextDevice(false);
      }, 500);
    }
  }, [getNextDevice, selectDevice]);

  const handleScroll = useCallback((e: React.UIEvent<HTMLDivElement>) => {
    if (isLoadingNextDevice || loading) return;

    const target = e.currentTarget;
    const scrollBottom = target.scrollHeight - target.scrollTop - target.clientHeight;
    const isAtBottom = scrollBottom <= 1;

    if (isAtBottom && schedules.length > 0) {
      isAtBottomRef.current = true;
    } else {
      isAtBottomRef.current = false;
    }
  }, [isLoadingNextDevice, loading, schedules.length]);

  const handleWheel = useCallback((e: React.WheelEvent<HTMLDivElement>) => {
    if (isLoadingNextDevice || loading || schedules.length === 0) return;

    if (e.deltaY > 0 && isAtBottomRef.current) {
      isAtBottomRef.current = false;
      loadNextDevice();
    }
  }, [isLoadingNextDevice, loading, schedules.length, loadNextDevice]);
  */

  // Auto-scroll to top after device change
  useEffect(() => {
    if (selectedDevice && scrollContainerRef.current) {
      scrollContainerRef.current.scrollTo({
        top: 0,
        behavior: 'auto'
      });
    }
  }, [selectedDevice]);

  // Display schedules with empty rows when no data (show 10 empty rows)
  const displaySchedules = React.useMemo(() => {
    if (schedules.length === 0) {
      return Array(18).fill(null).map((_, _index) => ({
        serialNumber: 0,
        scheduleId: '',
        description: '',
        label: '',
        autoManual: '',
        outputField: '',
        holiday1: '',
        status1: '',
        holiday2: '',
        status2: '',
      } as SchedulePoint));
    }
    return schedules;
  }, [schedules]);

  // Helper to check if row is an empty placeholder
  const isEmptyRow = (schedule: SchedulePoint) => {
    return !schedule.scheduleId && schedules.length === 0;
  };

  // Auto/Manual toggle handler
  const handleAutoManualToggle = async (item: SchedulePoint) => {
    const isAuto = isAutoMode(item.autoManual) ?? true;
    const newValue = autoManualCode(!isAuto);

    // Optimistic update
    setSchedules(prevSchedules =>
      prevSchedules.map(schedule =>
        schedule.serialNumber === item.serialNumber && schedule.scheduleId === item.scheduleId
          ? { ...schedule, autoManual: newValue }
          : schedule
      )
    );

    // TODO: Call API to update auto_manual value
  };

  // Column definitions mirroring the desktop SCHEDULE dialog (BacnetWeeklyRoutine.cpp):
  // NUM | Full Label | Auto/Manual | Output | Holiday1 | State1 | Holiday2 | State2 | Label
  const columns: TableColumnDefinition<SchedulePoint>[] = [
    // 1. Schedule ID
    createTableColumn<SchedulePoint>({
      columnId: 'scheduleId',
      renderHeaderCell: () => (
        <span>Schedule</span>
      ),
      renderCell: (item) => {
        return (
          <TableCellLayout>
            {!isEmptyRow(item) && (
              <div className={styles.headerCellWith8Gap}>
                <span>{item.scheduleId || '---'}</span>
              </div>
            )}
          </TableCellLayout>
        );
      },
    }),

    // 2. Full Label (= C++ description)
    createTableColumn<SchedulePoint>({
      columnId: 'description',
      renderHeaderCell: () => (
        <span>Full Label</span>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (item.description || '')}
        </TableCellLayout>
      ),
    }),

    // 3. Auto/Manual
    createTableColumn<SchedulePoint>({
      columnId: 'autoManual',
      renderHeaderCell: () => (
        <div className={styles.headerCell}>
          <span>Auto/Manual</span>
        </div>
      ),
      renderCell: (item) => {
        const isAuto = isAutoMode(item.autoManual) ?? true;
        return (
          <TableCellLayout>
            {!isEmptyRow(item) && (
              <div className={styles.headerCellWith8Gap}>
                <Switch
                  checked={!isAuto}
                  disabled={isAutoMode(item.autoManual) === undefined}
                  onChange={() => handleAutoManualToggle(item)}
                  title={autoManualText(item.autoManual)}
                  aria-label={`Auto/Manual: ${autoManualText(item.autoManual)}`}
                />
              </div>
            )}
          </TableCellLayout>
        );
      },
    }),

    // 4. Output (C++ value -> OFF / ON)
    createTableColumn<SchedulePoint>({
      columnId: 'outputField',
      renderHeaderCell: () => (
        <span>Output</span>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && onOffText(item.outputField)}
        </TableCellLayout>
      ),
    }),

    // 5. Holiday1 (override_1 holiday label)
    createTableColumn<SchedulePoint>({
      columnId: 'holiday1',
      renderHeaderCell: () => (
        <span>Holiday1</span>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (item.holiday1 || '')}
        </TableCellLayout>
      ),
    }),

    // 6. State1 (override_1_value -> OFF / ON)
    createTableColumn<SchedulePoint>({
      columnId: 'status1',
      renderHeaderCell: () => (
        <div className={styles.headerCell}>
          <span>State1</span>
        </div>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && onOffText(item.status1)}
        </TableCellLayout>
      ),
    }),

    // 7. Holiday2 (override_2 holiday label)
    createTableColumn<SchedulePoint>({
      columnId: 'holiday2',
      renderHeaderCell: () => (
        <span>Holiday2</span>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (item.holiday2 || '')}
        </TableCellLayout>
      ),
    }),

    // 8. State2 (override_2_value -> OFF / ON)
    createTableColumn<SchedulePoint>({
      columnId: 'status2',
      renderHeaderCell: () => (
        <div className={styles.headerCell}>
          <span>State2</span>
        </div>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && onOffText(item.status2)}
        </TableCellLayout>
      ),
    }),

    // 9. Label (C++ label)
    createTableColumn<SchedulePoint>({
      columnId: 'label',
      renderHeaderCell: () => (
        <span>Label</span>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (item.label || '')}
        </TableCellLayout>
      ),
    }),
  ];

  // Filtered schedules (sorting handled by DataGrid built-in sort)
  const filteredSchedules = displaySchedules.filter(schedule =>
    searchQuery === '' ||
    schedule.scheduleId?.toLowerCase().includes(searchQuery.toLowerCase()) ||
    schedule.description?.toLowerCase().includes(searchQuery.toLowerCase()) ||
    schedule.label?.toLowerCase().includes(searchQuery.toLowerCase()) ||
    schedule.holiday1?.toLowerCase().includes(searchQuery.toLowerCase()) ||
    schedule.holiday2?.toLowerCase().includes(searchQuery.toLowerCase())
  );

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
                  ERROR MESSAGE (if any)
                  ======================================== */}
              {error && (
                <div className={styles.errorNotice}>
                  <ErrorCircleRegular className={styles.iconError} />
                  <Text className={styles.textError}>
                    {error}
                  </Text>
                </div>
              )}

              {/* ========================================
                  TOOLBAR - Azure Portal Command Bar
                  Matches: ext-overview-assistant-toolbar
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
                      placeholder="Search schedules..."
                      value={searchQuery}
                      onChange={handleSearchChange}
                      spellCheck="false"
                      role="searchbox"
                      aria-label="Search schedules"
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
                    content={`Showing schedule points for ${selectedDevice.nameShowOnTree} (SN: ${selectedDevice.serialNumber}). This table displays all configured weekly routine schedules including holidays, outputs, and status information.`}
                    relationship="description"
                  >
                    <button
                      className={`${styles.toolbarButton} ${styles.clearFiltersButton}`}
                      title="Information"
                      aria-label="Information about this page"
                    >
                      <InfoRegular />
                    </button>
                  </Tooltip>
                </div>
              </div>

              {/* ========================================
                  HORIZONTAL DIVIDER
                  Matches: ext-overview-hr
                  ======================================== */}
              <div className={styles.noPadding}>
                <hr className={styles.overviewHr} />
              </div>
              </>
              )}

              {/* ========================================
                  DOCKING BODY - Main Content
                  Matches: msportalfx-docking-body
                  ======================================== */}
              <div className={styles.dockingBody}>

                {/* Loading State */}
                {loading && schedules.length === 0 && (
                  <div className={styles.loadingBar}>
                    <Spinner size="tiny" />
                    <Text size={200} weight="regular">Loading schedules...</Text>
                  </div>
                )}

                {/* No Device Selected */}
                {!selectedDevice && !loading && (
                  <div className={styles.noData}>
                    <div className={styles.centerText}>
                      <Text size={400} weight="semibold">No device selected</Text>
                      <br />
                      <Text size={200}>Please select a device from the tree to view schedules</Text>
                    </div>
                  </div>
                )}

                {/* Data Grid - Always show with header (even when there's an error) */}
                {selectedDevice && !loading && (
                  <div
                    ref={scrollContainerRef}
                    className={styles.scrollContainer}
                    // [DISABLED] Auto-switch-to-next-device on scroll — commented out for now.
                    // onScroll={handleScroll}
                    // onWheel={handleWheel}
                  >
                  <DataGrid
                    key={sortKey}
                    items={filteredSchedules}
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
                    <DataGridBody<SchedulePoint>>
                      {({ item, rowId }) => (
                        <DataGridRow<SchedulePoint> key={rowId}>
                          {({ renderCell }) => (
                            <DataGridCell>{renderCell(item)}</DataGridCell>
                          )}
                        </DataGridRow>
                      )}
                    </DataGridBody>
                  </DataGrid>

                  {/* No Data Message - Commented out - showing empty grid instead
                  {schedules.length === 0 && (
                    <div className={styles.emptyStateContainer}>
                      <div className={styles.emptyStateHeader}>
                        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg" className={styles.emptyStateIcon}>
                          <path d="M12 2C6.48 2 2 6.48 2 12C2 17.52 6.48 22 12 22C17.52 22 22 17.52 22 12C22 6.48 17.52 2 12 2ZM12 4C16.41 4 20 7.59 20 12C20 16.41 16.41 20 12 20C7.59 20 4 16.41 4 12C4 7.59 7.59 4 12 4ZM10 8V16H14V8H10Z" fill="currentColor"/>
                        </svg>
                        <Text size={400} weight="semibold">No schedules found</Text>
                      </div>
                      <Text size={300} style={{ display: 'block', marginBottom: '16px', color: '#605e5c', textAlign: 'center' }}>This device has no configured schedule points</Text>
                      <Button
                        appearance="subtle"
                        icon={<ArrowSyncRegular />}
                        onClick={fetchSchedules}
                        style={{ minWidth: '120px', fontWeight: 'normal' }}
                      >
                        Refresh
                      </Button>
                    </div>
                  )}
                  */}

                  {/* [DISABLED] Auto-load indicator — commented out for now.
                  {isLoadingNextDevice && (
                    <div className={styles.autoLoadIndicator}>
                      <Spinner size="tiny" />
                      <Text>Loading next device...</Text>
                    </div>
                  )}
                  */}
                </div>
              )}

              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};

export default SchedulesPage;