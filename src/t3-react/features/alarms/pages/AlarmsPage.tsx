/**
 * Alarms Page - desktop parity
 *
 * Mirrors the desktop ALARM window (C++ BacnetAlarmLog.cpp):
 * - 12 fixed rows shown in the grid (the panel log holds 16, C++ BAC_ALARMLOG_COUNT);
 *   a row is filled only when alarm == 1
 * - Columns: NUM | Panel | Message | Time | Acknowlege | Res | Delete
 * - Click Acknowlege toggles acknowledged 0/1; Res sets restored = 1 (one-way);
 *   Delete sets ddelete = 1 (one-way). Each click writes that record through
 *   Action 16 (UPDATE_WEBVIEW_LIST, entryType 12 = BAC_ALARMM) and then updates
 *   the ALARM_LOG table.
 */

import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useResponsive } from '@t3-shared/core/hooks/useResponsive';
import { AlarmsPageMobile } from '@t3-mobile/features/alarms/pages/AlarmsPageMobile';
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
} from '@fluentui/react-icons';
import { useDeviceTreeStore } from '../../devices/store/deviceTreeStore';
import { API_BASE_URL } from '@t3-react/config/constants';
import { PanelDataRefreshService } from '@t3-react/shared/services/panelDataRefreshService';
import styles from './AlarmsPage.module.css';
import { useRegisterCsvHandlers } from '@t3-react/shared/context/CsvOperationsContext';
import { exportToCsv } from '@t3-react/shared/utils/csvUtils';
import LogUtil from '@hvac/Util/LogUtil';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';

// C++ global_define.h constants
// The panel log holds 16 records (BAC_ALARMLOG_COUNT); the grid shows 12 rows.
const ALARM_LOG_DISPLAY_ROWS = 12;
const ALARM_TIME_MIN = 1420041600; // 2015-01-01
const ALARM_TIME_MAX = 2051193600; // 2035-01-01

interface AlarmLogEntry {
  serialNumber: number;
  index: number;         // 0-based row the panel uses (C++ entry_index)
  alarm: boolean;        // C++ alarm (1 = row active)
  panel: string;         // C++ alarm_panel
  message: string;       // C++ alarm_message
  alarmTime: number;     // C++ alarm_time (unix seconds)
  acknowledged: boolean; // C++ acknowledged (0/1)
  restored: boolean;     // C++ restored (0/1)
  ddelete: boolean;      // C++ ddelete (0/1)
}

type AlarmFlagPatch = Partial<Pick<AlarmLogEntry, 'acknowledged' | 'restored' | 'ddelete'>>;

const parseFlag = (value: unknown): boolean => {
  if (typeof value === 'number') return value !== 0;
  if (typeof value === 'boolean') return value;
  const text = String(value ?? '').trim().toLowerCase();
  return text === '1' || text === 'true' || text === 'yes' || text === 'ack' || text === 'done';
};

const emptyRow = (serialNumber: number, index: number): AlarmLogEntry => ({
  serialNumber,
  index,
  alarm: false,
  panel: '',
  message: '',
  alarmTime: 0,
  acknowledged: false,
  restored: false,
  ddelete: false,
});

/** ALARM_LOG row (SQLite column names) -> page model. */
const rowToAlarm = (row: any, position: number): AlarmLogEntry => {
  const rawIndex = row.Alarm_index ?? row.alarmIndex ?? row.alarm_index ?? row.index ?? position;
  const parsedIndex = Number(rawIndex);
  return {
    serialNumber: Number(row.SerialNumber ?? row.serialNumber ?? 0),
    index: Number.isFinite(parsedIndex) ? parsedIndex : position,
    alarm: parseFlag(row.Alarm ?? row.alarm),
    panel: String(row.Panel ?? row.panel ?? ''),
    message: String(row.Message ?? row.message ?? ''),
    alarmTime: Number(row.Alarm_time ?? row.alarmTime ?? row.alarm_time ?? row.time ?? 0),
    acknowledged: parseFlag(row.Acknowledged ?? row.acknowledged),
    restored: parseFlag(row.Restored ?? row.restored),
    ddelete: parseFlag(row.Ddelete ?? row.ddelete),
  };
};

const mergeAlarmRows = (rows: AlarmLogEntry[], serialNumber: number): AlarmLogEntry[] => {
  const slots = Array.from({ length: ALARM_LOG_DISPLAY_ROWS }, (_, index) => emptyRow(serialNumber, index));
  for (const row of rows) {
    if (row.index >= 0 && row.index < ALARM_LOG_DISPLAY_ROWS) {
      slots[row.index] = { ...row, serialNumber };
    }
  }
  return slots;
};

/** C++ BacnetAlarmLog.cpp Time column: "%y/%m/%d %H:%M:%S", blank outside 2015..2035. */
const formatAlarmTime = (unixSeconds: number): string => {
  if (!unixSeconds || unixSeconds < ALARM_TIME_MIN || unixSeconds > ALARM_TIME_MAX) return '';
  const date = new Date(unixSeconds * 1000);
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${pad(date.getFullYear() % 100)}/${pad(date.getMonth() + 1)}/${pad(date.getDate())} ` +
    `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
};

const AlarmsPageDesktop: React.FC = () => {
  const { selectedDevice, selectDevice, getFilteredDevices } = useDeviceTreeStore();
  const [alarms, setAlarms] = useState<AlarmLogEntry[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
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

  // Fetch the alarm log for the selected device
  const fetchAlarms = useCallback(async () => {
    if (!selectedDevice) {
      setAlarms([]);
      return;
    }

    setIsLoading(true);
    setError(null);
    try {
      const url = `${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/table/ALARM_LOG`;
      const response = await fetch(url);
      if (!response.ok) throw new Error(`Failed to fetch alarms: ${response.statusText}`);

      const data = await response.json();
      const rows: any[] = data.data || [];
      const mapped = rows.map((row, position) => ({
        ...rowToAlarm(row, position),
        serialNumber: selectedDevice.serialNumber,
      }));
      setAlarms(mergeAlarmRows(mapped, selectedDevice.serialNumber));
    } catch (err) {
      LogUtil.Error('Error fetching alarms:', err);
      setError(err instanceof Error ? err.message : 'Failed to fetch alarms');
    } finally {
      setIsLoading(false);
      setDbChecked(true);
    }
  }, [selectedDevice]);

  useEffect(() => {
    fetchAlarms();
  }, [fetchAlarms]);

  // Reset auto-refresh state when device changes
  useEffect(() => {
    setAutoRefreshed(false);
    setDbChecked(false);
    setStatus(null);
  }, [selectedDevice?.serialNumber]);

  // Auto-refresh once per device - only when the database has no alarm log yet
  useEffect(() => {
    if (!dbChecked || isLoading || !selectedDevice || autoRefreshed) return;
    if (deviceRefreshedRef.current === selectedDevice.serialNumber) return;

    const checkAndRefresh = async () => {
      deviceRefreshedRef.current = selectedDevice.serialNumber;

      if (alarms.some(row => row.alarm)) {
        setAutoRefreshed(true);
        return;
      }

      try {
        await PanelDataRefreshService.refreshAllAlarms(selectedDevice.serialNumber);
        await fetchAlarms();
        setAutoRefreshed(true);
      } catch (err) {
        LogUtil.Error('Auto-refresh failed:', err);
      }
    };

    checkAndRefresh();
  }, [dbChecked, isLoading, selectedDevice, autoRefreshed, fetchAlarms, alarms]);

  // Refresh from device (manual toolbar button)
  const handleRefreshFromDevice = async () => {
    if (!selectedDevice) return;
    setRefreshing(true);
    setError(null);
    setStatus(null);

    try {
      await PanelDataRefreshService.refreshAllAlarms(selectedDevice.serialNumber);
      await fetchAlarms();
    } catch (err) {
      LogUtil.Error('Refresh from device failed:', err);
      setError(err instanceof Error ? err.message : 'Failed to refresh from device');
    } finally {
      setRefreshing(false);
    }
  };

  usePageRefresh(handleRefreshFromDevice);

  const alarmRows = useMemo(
    () => mergeAlarmRows(alarms, serialNumber),
    [alarms, serialNumber]
  );

  // Display the fixed 12-row log, with optional search filtering over active rows
  const displayAlarms = useMemo(() => {
    const query = searchQuery.trim().toLowerCase();
    if (!query) return alarmRows;

    return alarmRows.filter(row => {
      if (!row.alarm) return false;
      return (
        String(row.index + 1).includes(query) ||
        row.panel.toLowerCase().includes(query) ||
        row.message.toLowerCase().includes(query) ||
        formatAlarmTime(row.alarmTime).toLowerCase().includes(query) ||
        (row.acknowledged ? 'ack' : 'unack').includes(query) ||
        (row.restored ? 'done' : 'no').includes(query) ||
        (row.ddelete ? 'yes' : 'no').includes(query)
      );
    });
  }, [alarmRows, searchQuery]);

  // ---------------------------------------------------------------- writes

  /** Action 16 (UPDATE_WEBVIEW_LIST) - writes the changed flag for one alarm row. */
  const writeAlarmToDevice = async (alarm: AlarmLogEntry, patch: AlarmFlagPatch): Promise<void> => {
    if (!selectedDevice) return;

    const payload: Record<string, unknown> = {
      action: 16,               // UPDATE_WEBVIEW_LIST
      panelId: selectedDevice.panelId || 1,
      serialNumber: selectedDevice.serialNumber,
      entryType: 12,            // BAC_ALARMM
      entryIndex: alarm.index,
    };
    if (patch.acknowledged !== undefined) payload.acknowledged = patch.acknowledged ? 1 : 0;
    if (patch.restored !== undefined) payload.restored = patch.restored ? 1 : 0;
    if (patch.ddelete !== undefined) payload.ddelete = patch.ddelete ? 1 : 0;

    const response = await fetch(`${API_BASE_URL}/api/t3000/ffi/call`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });

    if (!response.ok) {
      const errorText = await response.text();
      throw new Error(`Device update failed: ${response.status}: ${errorText}`);
    }
  };

  /** Store the same alarm log record in the ALARM_LOG table. */
  const saveAlarmToDatabase = async (alarm: AlarmLogEntry): Promise<void> => {
    if (!selectedDevice) return;
    const response = await fetch(
      `${API_BASE_URL}/api/t3_device/alarms/${selectedDevice.serialNumber}/batch_save`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          alarms: [{
            alarmIndex: alarm.index,
            alarm: alarm.alarm ? 1 : 0,
            panel: alarm.panel,
            message: alarm.message,
            alarmTime: alarm.alarmTime,
            acknowledged: alarm.acknowledged ? 1 : 0,
            restored: alarm.restored ? 1 : 0,
            ddelete: alarm.ddelete ? 1 : 0,
          }],
        }),
      }
    );

    if (!response.ok) {
      const errorText = await response.text();
      throw new Error(`Database save failed: ${response.status}: ${errorText}`);
    }
  };

  /** One change: optimistic UI, then the device, then the database. */
  const applyAlarmChange = async (alarm: AlarmLogEntry, patch: AlarmFlagPatch, note: string) => {
    const updated = { ...alarm, ...patch };
    const before = alarmRows;

    setIsSaving(true);
    setError(null);
    setStatus(null);
    setAlarms(before.map(row => (row.index === updated.index ? updated : row)));

    try {
      await writeAlarmToDevice(updated, patch);
      await saveAlarmToDatabase(updated);
      setStatus(`Alarm ${updated.index + 1}: ${note} written to the device`);
    } catch (err) {
      LogUtil.Error('Failed to write alarm:', err);
      setAlarms(before);
      setError(err instanceof Error ? err.message : 'Failed to write alarm');
    } finally {
      setIsSaving(false);
    }
  };

  // Desktop column clicks: Ack toggles, Res/Delete are one-way
  const handleAcknowledgeClick = (alarm: AlarmLogEntry) => {
    if (!alarm.alarm || isSaving) return;
    const next = !alarm.acknowledged;
    void applyAlarmChange(alarm, { acknowledged: next }, next ? 'Acknowledge = ACK' : 'Acknowledge = UNACK');
  };

  const handleRestoredClick = (alarm: AlarmLogEntry) => {
    if (!alarm.alarm || isSaving || alarm.restored) return;
    void applyAlarmChange(alarm, { restored: true }, 'Res = Done');
  };

  const handleDeleteClick = (alarm: AlarmLogEntry) => {
    if (!alarm.alarm || isSaving || alarm.ddelete) return;
    void applyAlarmChange(alarm, { ddelete: true }, 'Delete = YES');
  };

  // ---------------------------------------------------------------- CSV

  const handleExport = () => {
    const active = alarmRows.filter(row => row.alarm);
    if (active.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<AlarmLogEntry>[] = [
      { header: 'NUM', accessor: row => String(row.index + 1) },
      { header: 'Panel', accessor: row => row.panel },
      { header: 'Message', accessor: row => row.message },
      { header: 'Time', accessor: row => formatAlarmTime(row.alarmTime) },
      { header: 'Acknowlege', accessor: row => (row.acknowledged ? 'ACK' : '') },
      { header: 'Res', accessor: row => (row.restored ? 'Done' : 'NO') },
      { header: 'Delete', accessor: row => (row.ddelete ? 'YES' : 'NO') },
    ];
    exportToCsv(active, csvColumns, `alarms_${selectedDevice?.serialNumber || 'export'}.csv`);
  };

  useRegisterCsvHandlers(handleExport);

  const handleSearchChange = (event: React.ChangeEvent<HTMLInputElement>) => {
    setSearchQuery(event.target.value);
  };

  const handleSortChange = (_e: any, newState: any) => {
    const prev = prevSortRef.current;
    prevSortRef.current = newState;
    if (prev?.sortColumn === newState.sortColumn && prev?.sortDirection === 'descending' && newState.sortDirection === 'ascending') {
      setSortState(undefined);
      setSortKey(key => key + 1);
    } else {
      setSortState(newState);
    }
  };

  const renderClickableCell = (
    row: AlarmLogEntry,
    value: string,
    onClick: () => void,
    enabled: boolean,
    title: string
  ) => (
    <TableCellLayout>
      {row.alarm && (
        <div
          className={enabled ? styles.clickableCell : `${styles.clickableCell} ${styles.clickableCellDisabled}`}
          onClick={enabled ? onClick : undefined}
          title={title}
        >
          <Text size={200} weight="regular">{value || '\u00A0'}</Text>
        </div>
      )}
    </TableCellLayout>
  );

  // Column definitions mirroring the desktop ALARM dialog (BacnetAlarmLog.cpp):
  // NUM | Panel | Message | Time | Acknowlege | Res | Delete
  const columns: TableColumnDefinition<AlarmLogEntry>[] = [
    createTableColumn<AlarmLogEntry>({
      columnId: 'num',
      compare: (a, b) => a.index - b.index,
      renderHeaderCell: () => <span>NUM</span>,
      renderCell: (row) => (
        <TableCellLayout>
          {row.alarm && <span>{row.index + 1}</span>}
        </TableCellLayout>
      ),
    }),
    createTableColumn<AlarmLogEntry>({
      columnId: 'panel',
      compare: (a, b) => a.panel.localeCompare(b.panel),
      renderHeaderCell: () => <span>Panel</span>,
      renderCell: (row) => (
        <TableCellLayout>
          {row.alarm && <Text size={200} weight="regular">{row.panel || '\u00A0'}</Text>}
        </TableCellLayout>
      ),
    }),
    createTableColumn<AlarmLogEntry>({
      columnId: 'message',
      compare: (a, b) => a.message.localeCompare(b.message),
      renderHeaderCell: () => <span>Message</span>,
      renderCell: (row) => (
        <TableCellLayout>
          {row.alarm && <Text size={200} weight="regular">{row.message || '\u00A0'}</Text>}
        </TableCellLayout>
      ),
    }),
    createTableColumn<AlarmLogEntry>({
      columnId: 'time',
      compare: (a, b) => a.alarmTime - b.alarmTime,
      renderHeaderCell: () => <span>Time</span>,
      renderCell: (row) => (
        <TableCellLayout>
          {row.alarm && (
            <Text size={200} weight="regular">{formatAlarmTime(row.alarmTime) || '\u00A0'}</Text>
          )}
        </TableCellLayout>
      ),
    }),
    createTableColumn<AlarmLogEntry>({
      columnId: 'acknowledge',
      compare: (a, b) => Number(a.acknowledged) - Number(b.acknowledged),
      renderHeaderCell: () => <span>Acknowlege</span>,
      renderCell: (row) => renderClickableCell(
        row,
        row.acknowledged ? 'ACK' : '',
        () => handleAcknowledgeClick(row),
        !isSaving,
        row.acknowledged ? 'Click to unacknowledge' : 'Click to acknowledge'
      ),
    }),
    createTableColumn<AlarmLogEntry>({
      columnId: 'res',
      compare: (a, b) => Number(a.restored) - Number(b.restored),
      renderHeaderCell: () => <span>Res</span>,
      renderCell: (row) => renderClickableCell(
        row,
        row.restored ? 'Done' : 'NO',
        () => handleRestoredClick(row),
        !isSaving && !row.restored,
        row.restored ? 'Restored' : 'Click to mark as restored'
      ),
    }),
    createTableColumn<AlarmLogEntry>({
      columnId: 'delete',
      compare: (a, b) => Number(a.ddelete) - Number(b.ddelete),
      renderHeaderCell: () => <span>Delete</span>,
      renderCell: (row) => renderClickableCell(
        row,
        row.ddelete ? 'YES' : 'NO',
        () => handleDeleteClick(row),
        !isSaving && !row.ddelete,
        row.ddelete ? 'Deleted' : 'Click to mark as deleted'
      ),
    }),
  ];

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
                      <div className={styles.searchInputWrapper}>
                        <SearchRegular className={styles.searchIcon} />
                        <input
                          className={styles.searchInput}
                          type="text"
                          placeholder="Search alarms..."
                          value={searchQuery}
                          onChange={handleSearchChange}
                          spellCheck="false"
                          role="searchbox"
                          aria-label="Search alarms"
                        />
                      </div>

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

                      <Tooltip
                        content={`Showing alarm log for ${selectedDevice.nameShowOnTree} (SN: ${selectedDevice.serialNumber}). This table displays the 12-row alarm log read from the device.`}
                        relationship="description"
                      >
                        <button
                          className={styles.toolbarButton}
                          style={{ marginLeft: '8px' }}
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
                {isLoading && alarms.length === 0 && (
                  <div className={styles.loadingBar}>
                    <Spinner size="tiny" />
                    <Text size={200} weight="regular">Loading alarms...</Text>
                  </div>
                )}

                {!selectedDevice && !isLoading && (
                  <div className={styles.noData}>
                    <div style={{ textAlign: 'center' }}>
                      <Text size={400} weight="semibold">No device selected</Text>
                      <br />
                      <Text size={200}>Please select a device from the tree to view alarms</Text>
                    </div>
                  </div>
                )}

                {selectedDevice && !isLoading && (
                  <DataGrid
                    key={sortKey}
                    items={displayAlarms}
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
                    <DataGridBody<AlarmLogEntry>>
                      {({ item, rowId }) => (
                        <DataGridRow<AlarmLogEntry> key={rowId}>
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

export const AlarmsPage: React.FC = () => {
  const { isMobile } = useResponsive();
  if (isMobile) return <AlarmsPageMobile />;
  return <AlarmsPageDesktop />;
};

export default AlarmsPage;