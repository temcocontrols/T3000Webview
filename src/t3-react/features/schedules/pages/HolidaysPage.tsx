/**
 * Holidays Page - Azure Portal Complete Sample
 *
 * Complete Azure Portal blade layout matching Programs/Schedules pattern
 * Based on C++ BacnetAnnualRoutine.cpp structure:
 * - 5 columns: NUM, Full Label, Auto/Manual, Value, Label
 * - Auto/Manual toggle
 * - Inline editing for labels
 *
 * C++ Reference: T3000-Source/T3000/BacnetAnnualRoutine.cpp
 * - Column 0: ANNUAL_ROUTINE_NUM (checkbox)
 * - Column 1: ANNUAL_ROUTINE_FULL_LABEL (edit)   <- Str_annual_routine_point.description (20 chars)
 * - Column 2: ANNUAL_ROUTINE_AUTO_MANUAL (combobox)
 * - Column 3: ANNUAL_ROUTINE_VALUE (combobox, only enabled in Manual)
 * - Column 4: ANNUAL_ROUTINE_LABLE (edit)        <- Str_annual_routine_point.label (8 chars)
 * - Dates: gp_DayState[panel][index], 46 bytes (day-of-year bitmap), WRITEANNUALSCHEDULE_T3000
 *
 * Writes go to the device with Action 16 (UPDATE_WEBVIEW_LIST, entryType 5 = BAC_HOL);
 * the same record is then stored in the HOLIDAYS table.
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
  Link,
  Tooltip,
} from '@fluentui/react-components';
import { isAutoMode, autoManualCode } from '@t3-shared/utils/autoManual';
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
import { normalizeDates, datesToBitmap } from '@t3-react/shared/utils/holidayDates';
import { T3Database } from '@db';
import styles from './HolidaysPage.module.css';
import { useRegisterCsvHandlers } from '@t3-react/shared/context/CsvOperationsContext';
import { exportToCsv, parseCsvFile, mapCsvToObjects } from '@t3-react/shared/utils/csvUtils';
import LogUtil from '@hvac/Util/LogUtil';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';

// C++ Str_annual_routine_point field sizes (CM5/ud_str.h)
const DESCRIPTION_LENGTH = 20;  // description[21]
const LABEL_LENGTH = 8;         // label[9]

// Types based on the HOLIDAYS row + C++ BacnetAnnualRoutine structure
interface HolidayPoint {
  serialNumber: number;
  holidayId: string;      // HOL1..HOL4
  index: number;          // 0-based index the panel uses (C++ entry_index)
  description: string;    // "Full Label"
  label: string;          // "Label"
  autoManual: string;     // '0' = Auto, '1' = Manual
  value: string;          // '0' = OFF, '1' = ON
  dates: string;          // "01-01,12-25" (C++ gp_DayState 46-byte bitmap)
}

/** HOLIDAYS row (SQLite column names) -> page model. */
const rowToHoliday = (row: any, position: number): HolidayPoint => {
  const holidayId = String(row.Holiday_ID ?? row.holidayId ?? `HOL${position + 1}`);
  const idNumber = parseInt(holidayId.replace(/[^0-9]/g, ''), 10);
  return {
    serialNumber: Number(row.SerialNumber ?? row.serialNumber ?? 0),
    holidayId,
    index: Number.isFinite(idNumber) && idNumber > 0 ? idNumber - 1 : position,
    description: String(row.Description ?? row.description ?? ''),
    label: String(row.Label ?? row.label ?? ''),
    autoManual: String(row.Auto_Manual ?? row.autoManual ?? '0'),
    value: String(row.Holiday_Value ?? row.value ?? '0'),
    dates: String(row.Dates ?? row.dates ?? ''),
  };
};

const emptyRow = (serialNumber: number, position: number): HolidayPoint => ({
  serialNumber,
  holidayId: `HOL${position + 1}`,
  index: position,
  description: '',
  label: '',
  autoManual: '0',
  value: '0',
  dates: '',
});

export const HolidaysPage: React.FC = () => {
  // [DISABLED] Auto-switch-to-next-device on scroll — commented out for now.
  // const { selectedDevice, selectDevice, getNextDevice, getFilteredDevices } = useDeviceTreeStore();
  const { selectedDevice, selectDevice, getFilteredDevices } = useDeviceTreeStore();

  const [holidays, setHolidays] = useState<HolidayPoint[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [editingCell, setEditingCell] = useState<{ holidayId: string; field: 'description' | 'label' } | null>(null);
  const [editValue, setEditValue] = useState('');
  const [isSaving, setIsSaving] = useState(false);
  const [savingCell, setSavingCell] = useState(false);
  // Value column: double-click -> popup list (Schedules pattern)
  const [popupCell, setPopupCell] = useState<{ holidayId: string; x: number; y: number } | null>(null);
  // Edit column: the Edit Holiday window
  const [editor, setEditor] = useState<{
    holiday: HolidayPoint;
    description: string;
    label: string;
    autoManual: string;
    value: string;
    dates: string;
  } | null>(null);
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

  // Fetch holidays for selected device
  const fetchHolidays = useCallback(async () => {
    if (!selectedDevice) {
      setHolidays([]);
      return;
    }

    setLoading(true);
    setError(null);

    try {
      const url = `${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/table/HOLIDAYS`;
      const response = await fetch(url);

      if (!response.ok) {
        throw new Error(`Failed to fetch holidays: ${response.statusText}`);
      }

      const data = await response.json();
      const rows: any[] = data.data || [];
      setHolidays(rows.map((row, position) => ({
        ...rowToHoliday(row, position),
        serialNumber: selectedDevice.serialNumber,
      })));
    } catch (err) {
      const errorMessage = err instanceof Error ? err.message : 'Failed to load holidays';
      setError(errorMessage);
      LogUtil.Error('Error fetching holidays:', err);
      // DON'T clear holidays on database fetch error - preserve what we have
    } finally {
      setLoading(false);
      setDbChecked(true);
    }
  }, [selectedDevice]);

  useEffect(() => {
    fetchHolidays();
  }, [fetchHolidays]);

  // Reset auto-refresh state when device changes (don't clear data to avoid visual flash)
  useEffect(() => {
    setAutoRefreshed(false);
    setDbChecked(false);
    setStatus(null);
  }, [selectedDevice?.serialNumber]);

  // Auto-refresh once per device - ONLY if database is empty after initial DB fetch
  useEffect(() => {
    if (!dbChecked || loading || !selectedDevice || autoRefreshed) return;
    if (deviceRefreshedRef.current === selectedDevice.serialNumber) return;

    const checkAndRefresh = async () => {
      deviceRefreshedRef.current = selectedDevice.serialNumber;

      // Check if database has holiday data
      if (holidays.length > 0) {
        setAutoRefreshed(true);
        return;
      }

      try {
        const serial = selectedDevice.serialNumber;
        await PanelDataRefreshService.refreshAllHolidays(serial);
        // Data already saved by service, just reload from database
        await fetchHolidays();
        setAutoRefreshed(true);
      } catch (err) {
        LogUtil.Error('Auto-refresh failed:', err);
      }
    };

    checkAndRefresh();
  }, [dbChecked, loading, selectedDevice, autoRefreshed, fetchHolidays, holidays.length]);

  // Refresh from device (Trigger #2 - Manual button)
  const handleRefreshFromDevice = async () => {
    if (!selectedDevice) return;
    setRefreshing(true);
    setError(null);
    setStatus(null);

    try {
      const serial = selectedDevice.serialNumber;
      await PanelDataRefreshService.refreshAllHolidays(serial);
      // Data already saved by service, just reload from database
      await fetchHolidays();
    } catch (err) {
      LogUtil.Error('Refresh from device failed:', err);
      setError(err instanceof Error ? err.message : 'Failed to refresh from device');
    } finally {
      setRefreshing(false);
    }
  };

  usePageRefresh(handleRefreshFromDevice);

  const handleExport = () => {
    if (holidays.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<HolidayPoint>[] = [
      { header: 'Holiday', accessor: h => h.holidayId },
      { header: 'Full Label', accessor: h => h.description },
      { header: 'Auto/Manual', accessor: h => h.autoManual },
      { header: 'Value', accessor: h => h.value },
      { header: 'Label', accessor: h => h.label },
      { header: 'Dates', accessor: h => h.dates },
    ];
    exportToCsv(holidays, csvColumns, `holidays_${selectedDevice?.serialNumber || 'export'}.csv`);
  };

  const handleImport = async (file: File) => {
    const { headers, rows } = await parseCsvFile(file);
    if (rows.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<HolidayPoint>[] = [
      { header: 'Holiday', accessor: h => h.holidayId, setter: (h, v) => { h.holidayId = v; } },
      { header: 'Full Label', accessor: h => h.description, setter: (h, v) => { h.description = v; } },
      { header: 'Auto/Manual', accessor: h => h.autoManual, setter: (h, v) => { h.autoManual = v; } },
      { header: 'Value', accessor: h => h.value, setter: (h, v) => { h.value = v; } },
      { header: 'Label', accessor: h => h.label, setter: (h, v) => { h.label = v; } },
      { header: 'Dates', accessor: h => h.dates, setter: (h, v) => { h.dates = v; } },
    ];
    const imported = mapCsvToObjects(headers, rows, csvColumns, () => ({
      serialNumber: selectedDevice?.serialNumber || 0,
    } as HolidayPoint));
    setHolidays(imported);
  };

  // Register CSV export/import handlers with global context (Tools menu)
  useRegisterCsvHandlers(handleExport, handleImport);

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

    if (isAtBottom && holidays.length > 0) {
      isAtBottomRef.current = true;
    } else {
      isAtBottomRef.current = false;
    }
  }, [isLoadingNextDevice, loading, holidays.length]);

  const handleWheel = useCallback((e: React.WheelEvent<HTMLDivElement>) => {
    if (isLoadingNextDevice || loading || holidays.length === 0) return;

    if (e.deltaY > 0 && isAtBottomRef.current) {
      isAtBottomRef.current = false;
      loadNextDevice();
    }
  }, [isLoadingNextDevice, loading, holidays.length, loadNextDevice]);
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

  // Display holidays with search filtering
  const displayHolidays = React.useMemo(() => {
    let filtered = holidays;
    if (searchQuery.trim() && holidays.length > 0) {
      const q = searchQuery.toLowerCase();
      filtered = holidays.filter(h =>
        h.holidayId.toLowerCase().includes(q) ||
        h.description.toLowerCase().includes(q) ||
        h.label.toLowerCase().includes(q) ||
        h.dates.toLowerCase().includes(q)
      );
    }
    if (holidays.length === 0) {
      const serial = selectedDevice?.serialNumber || 0;
      return Array.from({ length: 4 }, (_, position) => emptyRow(serial, position));
    }
    return filtered;
  }, [holidays, searchQuery, selectedDevice?.serialNumber]);

  // Helper to check if row is an empty placeholder
  const isEmptyRow = (holiday: HolidayPoint) => holidays.length === 0;

  // ---------------------------------------------------------------- writes

  /** Action 16 (UPDATE_WEBVIEW_LIST) - writes the whole holiday record to the panel. */
  const writeHolidayToDevice = async (holiday: HolidayPoint): Promise<void> => {
    if (!selectedDevice) return;
    const payload: Record<string, unknown> = {
      action: 16,               // UPDATE_WEBVIEW_LIST
      panelId: selectedDevice.panelId || 1,
      serialNumber: selectedDevice.serialNumber,
      entryType: 5,             // BAC_HOL
      entryIndex: holiday.index,
      description: holiday.description,
      label: holiday.label,
      auto_manual: holiday.autoManual === '1' ? 1 : 0,
      value: holiday.value === '1' ? 1 : 0,
    };
    // 46-byte day-of-year bitmap (C++ gp_DayState[panel][index]) - only sent when the
    // row carries dates, otherwise the panel keeps whatever it has.
    if (holiday.dates.trim()) {
      payload.data = datesToBitmap(holiday.dates);
    }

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

  /** Store the same record in the HOLIDAYS table. */
  const saveHolidayToDatabase = async (holiday: HolidayPoint): Promise<void> => {
    if (!selectedDevice) return;
    const db = new T3Database(`${API_BASE_URL}/api`);
    await db.holidays.batchSave(selectedDevice.serialNumber, [{
      Holiday_ID: holiday.holidayId,
      description: holiday.description,
      label: holiday.label,
      autoManual: holiday.autoManual,
      value: holiday.value,
      status: '',
      dates: holiday.dates,
    } as any]);
  };

  /** One change: optimistic UI, then the device, then the database. */
  const applyHolidayChange = async (holiday: HolidayPoint, patch: Partial<HolidayPoint>, note: string) => {
    const updated = { ...holiday, ...patch };
    const before = holidays;

    setIsSaving(true);
    setError(null);
    setStatus(null);
    setHolidays(prev => prev.map(h => (h.holidayId === holiday.holidayId ? updated : h)));

    try {
      await writeHolidayToDevice(updated);
      await saveHolidayToDatabase(updated);
      setStatus(`${updated.holidayId}: ${note} written to the device`);
    } catch (err) {
      LogUtil.Error('Failed to write holiday:', err);
      setHolidays(before);
      setError(err instanceof Error ? err.message : 'Failed to write holiday');
    } finally {
      setIsSaving(false);
    }
  };

  // Text cells (Full Label / Label): double-click -> input + Save button
  // (same pattern as the SCHEDULES page, SchedulesPage.tsx renderTextCell)
  const startTextEdit = (holiday: HolidayPoint, field: 'description' | 'label') => {
    setPopupCell(null);
    setEditingCell({ holidayId: holiday.holidayId, field });
    setEditValue(holiday[field] ?? '');
  };

  const commitTextEdit = async () => {
    const cell = editingCell;
    if (!cell) return;
    setEditingCell(null);

    const holiday = holidays.find(h => h.holidayId === cell.holidayId);
    if (!holiday) return;
    const field = cell.field;
    const current = holiday[field] ?? '';
    if (editValue === current) return;

    setSavingCell(true);
    await applyHolidayChange(holiday, { [field]: editValue } as Partial<HolidayPoint>,
      field === 'description' ? 'Full Label' : 'Label');
    setSavingCell(false);
  };

  const handleTextEditKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      void commitTextEdit();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      setEditingCell(null);
    }
  };

  // Value cell (OFF / ON): double-click -> popup list
  const openPopup = (event: React.MouseEvent, holiday: HolidayPoint) => {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    setEditingCell(null);
    setPopupCell({ holidayId: holiday.holidayId, x: rect.left, y: rect.bottom + 2 });
  };

  useEffect(() => {
    if (!popupCell) return;
    const onMouseDown = (event: MouseEvent) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest?.(`.${styles.cellPopup}`)) return;
      setPopupCell(null);
    };
    document.addEventListener('mousedown', onMouseDown);
    return () => document.removeEventListener('mousedown', onMouseDown);
  }, [popupCell]);

  const popupHoliday = popupCell ? holidays.find(h => h.holidayId === popupCell.holidayId) : undefined;
  const popupOptions = [{ value: '0', label: 'OFF' }, { value: '1', label: 'ON' }];
  const popupCurrentValue = popupHoliday ? (popupHoliday.value === '1' ? '1' : '0') : '';

  const choosePopupOption = async (value: string) => {
    const holiday = popupHoliday;
    setPopupCell(null);
    if (!holiday) return;
    await applyHolidayChange(holiday, { value }, value === '1' ? 'Value = ON' : 'Value = OFF');
  };

  // Auto/Manual toggle (C++ 0 = Auto, 1 = Manual)
  const handleAutoManualToggle = async (item: HolidayPoint) => {
    const isAuto = isAutoMode(item.autoManual) ?? true;
    const next = autoManualCode(!isAuto);
    await applyHolidayChange(item, { autoManual: next }, next === '1' ? 'Auto/Manual = Manual' : 'Auto/Manual = Auto');
  };

  // ── Edit Holiday window (desktop: AnnualRout_InsertDia date list) ──
  const openHolidayEditor = (holiday: HolidayPoint) => {
    setPopupCell(null);
    setEditingCell(null);
    setEditor({
      holiday,
      description: holiday.description,
      label: holiday.label,
      autoManual: holiday.autoManual,
      value: holiday.value,
      dates: holiday.dates,
    });
  };

  const saveHolidayEditor = async () => {
    const current = editor;
    if (!current) return;

    const normalized = normalizeDates(current.dates);
    if (normalized === null) {
      setError('Dates must be a comma separated list of MM-DD entries, e.g. 01-01,12-25 (February 29 does not exist on the panel)');
      return;
    }

    setEditor(null);
    await applyHolidayChange(
      current.holiday,
      {
        description: current.description,
        label: current.label,
        autoManual: current.autoManual,
        value: current.value,
        dates: normalized,
      },
      'holiday'
    );
  };

  // Render helper shared by the editable text columns (same shape as SchedulesPage.renderTextCell)
  const renderTextCell = (item: HolidayPoint, field: 'description' | 'label') => {
    if (isEmptyRow(item)) return <TableCellLayout />;
    const isEditing = editingCell?.holidayId === item.holidayId && editingCell?.field === field;
    const value = item[field] ?? '';

    return (
      <TableCellLayout>
        {isEditing ? (
          <div className={styles.editInputContainer}>
            <input
              type="text"
              className={`${styles.editInput} ${styles.flex1}`}
              value={editValue}
              onChange={(e) => setEditValue(e.target.value)}
              onBlur={() => void commitTextEdit()}
              onKeyDown={handleTextEditKeyDown}
              autoFocus
              disabled={savingCell}
              maxLength={field === 'description' ? DESCRIPTION_LENGTH : LABEL_LENGTH}
              placeholder={field === 'description' ? 'Full Label' : 'Label'}
              aria-label={field === 'description' ? 'Edit full label' : 'Edit label'}
            />
            <button
              onClick={(e) => {
                e.stopPropagation();
                void commitTextEdit();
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
            onDoubleClick={() => startTextEdit(item, field)}
            title="Double-click to edit"
          >
            {/* a blank cell still needs a hit area to be double-clicked */}
            <Text size={200} weight="regular">{value || '\u00A0'}</Text>
          </div>
        )}
      </TableCellLayout>
    );
  };

  // Column definitions mirroring the desktop ANNUAL ROUTINE dialog (BacnetAnnualRoutine.cpp):
  // NUM | Full Label | Auto/Manual | Value | Label | Action
  const columns: TableColumnDefinition<HolidayPoint>[] = [
    // 1. NUM
    createTableColumn<HolidayPoint>({
      columnId: 'holidayId',
      renderHeaderCell: () => (
        <span>NUM</span>
      ),
      renderCell: (item) => {
        return (
          <TableCellLayout>
            {!isEmptyRow(item) && (
              <div className={styles.flexCenter8Gap}>
                <span>{item.holidayId}</span>
              </div>
            )}
          </TableCellLayout>
        );
      },
    }),

    // 2. Full Label (= C++ description)
    createTableColumn<HolidayPoint>({
      columnId: 'fullLabel',
      renderHeaderCell: () => (
        <span>Full Label</span>
      ),
      renderCell: (item) => renderTextCell(item, 'description'),
    }),

    // 3. Auto/Manual (switch only, as on the SCHEDULES grid)
    createTableColumn<HolidayPoint>({
      columnId: 'autoManual',
      renderHeaderCell: () => (
        <div className={styles.headerCell}>
          <span>Auto/Man</span>
        </div>
      ),
      renderCell: (item) => {
        const isAuto = isAutoMode(item.autoManual) ?? true;
        const modeText = isAuto ? 'Auto' : 'Manual';
        return (
          <TableCellLayout>
            {!isEmptyRow(item) && (
              <div className={styles.headerCellWith8Gap}>
                <Switch
                  checked={!isAuto}
                  disabled={isAutoMode(item.autoManual) === undefined || isSaving}
                  onChange={() => handleAutoManualToggle(item)}
                  title={modeText}
                  aria-label={`Auto/Manual: ${modeText}`}
                />
              </div>
            )}
          </TableCellLayout>
        );
      },
    }),

    // 4. Value (C++ value -> OFF / ON), double-click -> popup list
    createTableColumn<HolidayPoint>({
      columnId: 'value',
      renderHeaderCell: () => (
        <span>Value</span>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (
            <div
              className={styles.editableCell}
              onDoubleClick={(e) => openPopup(e, item)}
              title="Double-click to edit"
            >
              <Text size={200} weight="regular">{item.value === '1' ? 'ON' : 'OFF'}</Text>
            </div>
          )}
        </TableCellLayout>
      ),
    }),

    // 5. Label (C++ label)
    createTableColumn<HolidayPoint>({
      columnId: 'label',
      renderHeaderCell: () => (
        <span>Label</span>
      ),
      renderCell: (item) => renderTextCell(item, 'label'),
    }),

    // 6. Action - opens the Edit Holiday window for this row
    createTableColumn<HolidayPoint>({
      columnId: 'action',
      renderHeaderCell: () => (
        <div className={styles.headerCell}>
          <span>Action</span>
        </div>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (
            <Link
              href="#"
              title={`Edit calendar day for ${item.holidayId}`}
              onClick={(event) => {
                event.preventDefault();
                event.stopPropagation();
                openHolidayEditor(item);
              }}
            >
              Edit calendar day
            </Link>
          )}
        </TableCellLayout>
      ),
    }),
  ];

  return (
    <>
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
              <div className={styles.errorMessage}>
                <ErrorCircleRegular className={styles.iconError} />
                <Text className={styles.textError}>
                  {error}
                </Text>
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
                    placeholder="Search holidays..."
                    value={searchQuery}
                    onChange={handleSearchChange}
                    spellCheck="false"
                    role="searchbox"
                    aria-label="Search holidays"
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

                {/* Info Button with Tooltip */}
                <Tooltip
                  content={`Showing holidays for ${selectedDevice.nameShowOnTree} (SN: ${selectedDevice.serialNumber}). This table displays all configured annual routine/holiday schedules including labels, auto/manual modes, and values.`}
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

          {/* HORIZONTAL DIVIDER */}
          <div className={styles.noPadding}>
            <hr className={styles.overviewHr} />
          </div>
          </>
          )}

            {/* DOCKING BODY */}
            <div className={styles.dockingBody}>

              {loading && holidays.length === 0 && (
                <div className={styles.loadingBar}>
                  <Spinner size="tiny" />
                  <Text size={200} weight="regular">Loading holidays...</Text>
                </div>
              )}

              {!selectedDevice && !loading && (
                <div className={styles.noData}>
                  <div className={styles.centerText}>
                    <Text size={400} weight="semibold">No device selected</Text>
                    <br />
                    <Text size={200}>Please select a device from the tree to view holidays</Text>
                  </div>
                </div>
              )}

              {selectedDevice && !loading && (
                <div
                  ref={scrollContainerRef}
                  className={styles.scrollContainer}
                  // [DISABLED] Auto-switch-to-next-device on scroll — commented out for now.
                  // onScroll={handleScroll}
                  // onWheel={handleWheel}
                >
                  {/* No `resizableColumns`: Fluent then pins every column to an inline
                      150px width (useTableColumnResizeState DEFAULT_WIDTH), which leaves the
                      grid short of the container. The column widths come from the
                      nth-child rules in HolidaysPage.module.css instead, so the grid always
                      fills the width. */}
                  <DataGrid
                    key={sortKey}
                    items={displayHolidays}
                    columns={columns}
                    sortable
                    sortState={sortState}
                    onSortChange={handleSortChange}
                    style={{ width: '100%', border: '1px solid #d1d1d1', borderRadius: 0, backgroundColor: '#fff' }}
                  >
                    <DataGridHeader>
                      <DataGridRow>
                        {({ renderHeaderCell }) => (
                          <DataGridHeaderCell>{renderHeaderCell()}</DataGridHeaderCell>
                        )}
                      </DataGridRow>
                    </DataGridHeader>
                    <DataGridBody<HolidayPoint>>
                      {({ item, rowId }) => (
                        <DataGridRow<HolidayPoint> key={rowId}>
                          {({ renderCell }) => (
                            <DataGridCell>{renderCell(item)}</DataGridCell>
                          )}
                        </DataGridRow>
                      )}
                    </DataGridBody>
                  </DataGrid>

                  {/* No Data Message - Commented out - showing empty grid instead
                  {holidays.length === 0 && (
                    <div className={styles.emptyStateContainer}>
                      <div className={styles.emptyStateHeader}>
                        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg" className={styles.emptyStateIcon}>
                          <path d="M12 2C6.48 2 2 6.48 2 12C2 17.52 6.48 22 12 22C17.52 22 22 17.52 22 12C22 6.48 17.52 2 12 2ZM12 4C16.41 4 20 7.59 20 12C20 16.41 16.41 20 12 20C7.59 20 4 16.41 4 12C4 7.59 7.59 4 12 4ZM10 8V16H14V8H10Z" fill="currentColor"/>
                        </svg>
                        <Text size={400} weight="semibold">No holidays found</Text>
                      </div>
                      <Text size={300} style={{ display: 'block', marginBottom: '16px', color: '#605e5c', textAlign: 'center' }}>This device has no configured holiday points</Text>
                      <Button
                        appearance="subtle"
                        icon={<ArrowSyncRegular />}
                        onClick={handleRefreshFromDatabase}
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

      {/* Popup list editor for Value (OFF / ON) - same pattern as the SCHEDULES grid */}
      {popupCell && popupHoliday && (
        <div
          className={styles.cellPopup}
          style={{ left: popupCell.x, top: popupCell.y }}
          role="listbox"
        >
          {popupOptions.map(option => (
            <button
              key={option.value}
              className={`${styles.cellPopupOption} ${option.value === popupCurrentValue ? styles.cellPopupOptionActive : ''}`}
              onClick={() => void choosePopupOption(option.value)}
              role="option"
              aria-selected={option.value === popupCurrentValue}
            >
              {option.label}
            </button>
          ))}
        </div>
      )}

      {/* Edit Holiday window (desktop: AnnualRout_InsertDia date list) */}
      {editor && (
        <div className={styles.modalOverlay} onMouseDown={() => setEditor(null)}>
          <div
            className={styles.modal}
            role="dialog"
            aria-modal="true"
            aria-label={`Edit Holiday ${editor.holiday.holidayId}`}
            onMouseDown={(e) => e.stopPropagation()}
          >
            <div className={styles.modalHeader}>
              <span>Edit Holiday {editor.holiday.holidayId}</span>
              <button className={styles.modalClose} onClick={() => setEditor(null)} aria-label="Close">×</button>
            </div>
            <div className={styles.modalBody}>
              <div className={styles.modalRow}>
                <label className={styles.modalLabel} htmlFor="holiday-full-label">Full Label</label>
                <input
                  id="holiday-full-label"
                  className={styles.modalInput}
                  type="text"
                  maxLength={DESCRIPTION_LENGTH}
                  value={editor.description}
                  onChange={(e) => setEditor({ ...editor, description: e.target.value })}
                />
              </div>
              <div className={styles.modalRow}>
                <label className={styles.modalLabel} htmlFor="holiday-label">Label</label>
                <input
                  id="holiday-label"
                  className={styles.modalInput}
                  type="text"
                  maxLength={LABEL_LENGTH}
                  value={editor.label}
                  onChange={(e) => setEditor({ ...editor, label: e.target.value })}
                />
              </div>
              <div className={styles.modalRow}>
                <span className={styles.modalLabel}>Auto/Manual</span>
                <Switch
                  checked={editor.autoManual === '1'}
                  onChange={(_e, data) => setEditor({ ...editor, autoManual: data.checked ? '1' : '0' })}
                  title={editor.autoManual === '1' ? 'Manual' : 'Auto'}
                  aria-label={`Auto/Manual: ${editor.autoManual === '1' ? 'Manual' : 'Auto'}`}
                />
              </div>
              <div className={styles.modalRow}>
                <label className={styles.modalLabel} htmlFor="holiday-value">Value</label>
                <select
                  id="holiday-value"
                  className={styles.modalSelect}
                  value={editor.value === '1' ? '1' : '0'}
                  onChange={(e) => setEditor({ ...editor, value: e.target.value })}
                >
                  <option value="0">OFF</option>
                  <option value="1">ON</option>
                </select>
              </div>
              <div className={styles.modalRow}>
                <label className={styles.modalLabel} htmlFor="holiday-dates">Dates</label>
                <input
                  id="holiday-dates"
                  className={styles.modalInput}
                  type="text"
                  placeholder="01-01,12-25"
                  value={editor.dates}
                  onChange={(e) => setEditor({ ...editor, dates: e.target.value })}
                />
              </div>
            </div>
            <div className={styles.modalFooter}>
              <button className={styles.secondaryButton} onClick={() => setEditor(null)} disabled={isSaving}>
                Cancel
              </button>
              <button className={styles.primaryButton} onClick={() => void saveHolidayEditor()} disabled={isSaving}>
                Save
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
};