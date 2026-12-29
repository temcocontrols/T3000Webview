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
  Link,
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
  SaveRegular,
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

/** Editable text cells (double-click -> inline input + Save). */
type TextField = 'description' | 'label';
/** Editable list cells (double-click -> popup list). */
type ListField = 'outputField' | 'status1' | 'status2' | 'holiday1' | 'holiday2';
/** One cell of the weekly time table (desktop CBacnetScheduleTime). */
interface ScheduleCell {
  hours: number;
  minutes: number;
  /** 1 = ON row in use, 0 = OFF row in use, anything else = empty cell */
  flag: number;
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

  // ── Inline editing ────────────────────────────────────────────────────────
  // Same fields the desktop SCHEDULE dialog edits (BacnetWeeklyRoutine.cpp):
  //   description / label      -> text (EditBox)
  //   output / state1 / state2 -> OFF / ON (combo)
  //   holiday1 / holiday2      -> (none) / AR1..AR4 (combo)
  // Writes go to PUT /api/t3_device/schedules/:serial/:index -> Action 16 -> device.
  const [editingCell, setEditingCell] = useState<{ scheduleId: string; field: TextField } | null>(null);
  const [editValue, setEditValue] = useState('');
  const [savingCell, setSavingCell] = useState(false);
  const [popupCell, setPopupCell] = useState<{ scheduleId: string; field: ListField; x: number; y: number } | null>(null);

  // "SCH1" -> 0 (the device index the update route expects)
  const scheduleIndexOf = (scheduleId?: string): number => {
    const match = /^SCH(\d+)$/i.exec(scheduleId ?? '');
    return match ? parseInt(match[1], 10) - 1 : -1;
  };

  /** Send one field to the device and mirror it in the grid. */
  const putScheduleField = async (
    schedule: SchedulePoint,
    payload: Record<string, string | number>,
    optimistic: Partial<SchedulePoint>
  ): Promise<boolean> => {
    const index = scheduleIndexOf(schedule.scheduleId);
    if (!selectedDevice || index < 0) return false;

    try {
      const response = await fetch(
        `${API_BASE_URL}/api/t3_device/schedules/${selectedDevice.serialNumber}/${index}`,
        {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(payload),
        }
      );
      if (!response.ok) {
        throw new Error(`HTTP error! status: ${response.status} ${await response.text()}`);
      }
      setSchedules(prev =>
        prev.map(s => (s.scheduleId === schedule.scheduleId ? { ...s, ...optimistic } : s))
      );
      return true;
    } catch (err) {
      LogUtil.Error('[Schedules] field update failed:', err);
      setError(err instanceof Error ? err.message : 'Failed to update schedule');
      return false;
    }
  };

  const handleAutoManualToggle = async (item: SchedulePoint) => {
    const isAuto = isAutoMode(item.autoManual) ?? true;
    const newValue = autoManualCode(!isAuto);
    await putScheduleField(item, { autoManual: Number(newValue) }, { autoManual: newValue });
  };

  // Text cells (Full Label / Label): double-click -> input + Save button
  const startTextEdit = (schedule: SchedulePoint, field: TextField) => {
    setPopupCell(null);
    setEditingCell({ scheduleId: schedule.scheduleId || '', field });
    setEditValue((field === 'description' ? schedule.description : schedule.label) ?? '');
  };

  const commitTextEdit = async () => {
    const cell = editingCell;
    if (!cell) return;
    setEditingCell(null);

    const schedule = schedules.find(s => s.scheduleId === cell.scheduleId);
    if (!schedule) return;
    const current = (cell.field === 'description' ? schedule.description : schedule.label) ?? '';
    if (editValue === current) return;

    setSavingCell(true);
    const payload: Record<string, string | number> = { [cell.field]: editValue };
    const optimistic: Partial<SchedulePoint> =
      cell.field === 'description' ? { description: editValue } : { label: editValue };
    await putScheduleField(schedule, payload, optimistic);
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

  // List cells (Output / State1 / State2 / Holiday1 / Holiday2): double-click -> popup list
  const openPopup = (event: React.MouseEvent, schedule: SchedulePoint, field: ListField) => {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    setEditingCell(null);
    setPopupCell({ scheduleId: schedule.scheduleId || '', field, x: rect.left, y: rect.bottom + 2 });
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

  const popupSchedule = popupCell ? schedules.find(s => s.scheduleId === popupCell.scheduleId) : undefined;
  const popupIsHoliday = popupCell?.field === 'holiday1' || popupCell?.field === 'holiday2';
  const popupOptions = popupIsHoliday
    ? [{ value: '0', label: '(none)' }, ...Array.from({ length: 4 }, (_, i) => ({ value: String(i + 1), label: `AR${i + 1}` }))]
    : [{ value: '0', label: 'OFF' }, { value: '1', label: 'ON' }];

  // Which option is currently stored (holiday cells hold the label text, e.g. "AR2")
  const popupCurrentValue = (() => {
    if (!popupCell || !popupSchedule) return '';
    const field = popupCell.field;
    if (popupIsHoliday) {
      const text = String((field === 'holiday1' ? popupSchedule.holiday1 : popupSchedule.holiday2) ?? '');
      const match = /(\d+)/.exec(text);
      return match ? String(parseInt(match[1], 10)) : '0';
    }
    const text = String(popupSchedule[field] ?? '');
    return onOffText(text) === 'ON' ? '1' : '0';
  })();

  const choosePopupOption = async (value: string) => {
    const cell = popupCell;
    const schedule = popupSchedule;
    setPopupCell(null);
    if (!cell || !schedule) return;

    const display = popupIsHoliday ? (value === '0' ? '' : `AR${value}`) : value;
    await putScheduleField(
      schedule,
      { [cell.field]: Number(value) || 0 },
      listFieldOptimistic(cell.field, display)
    );
  };

  const listFieldOptimistic = (field: ListField, display: string): Partial<SchedulePoint> => {
    switch (field) {
      case 'outputField':
        return { outputField: display };
      case 'status1':
        return { status1: display };
      case 'status2':
        return { status2: display };
      case 'holiday1':
        return { holiday1: display };
      case 'holiday2':
        return { holiday2: display };
    }
  };

  // ── Edit Schedule window (desktop: CBacnetScheduleTime) + Sub Panel Zone ──
  // 8 rows x 9 columns of { hours, minutes, flag }:
  //   even row = "ON" (switch on at that time), odd row = "OFF"
  //   flag 1 = ON row in use, 0 = OFF row in use, anything else = cell empty
  //   columns: Monday..Sunday (0..6), Holiday1 (7), Holiday2 (8)
  const [timeDialog, setTimeDialog] = useState<{ schedule: SchedulePoint; time: ScheduleCell[][]; label?: string } | null>(null);
  const [timeLoading, setTimeLoading] = useState(false);
  const [timeSaving, setTimeSaving] = useState(false);
  const [timeEditCell, setTimeEditCell] = useState<{ col: number; row: number; value: string } | null>(null);
  const [timeWarning, setTimeWarning] = useState<string | null>(null);
  const [clearConfirmOpen, setClearConfirmOpen] = useState(false);

  const DAY_LABELS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday', 'Holiday1', 'Holiday2'];

  const emptyGrid = (): ScheduleCell[][] =>
    Array.from({ length: 9 }, () => Array.from({ length: 8 }, () => ({ hours: 0, minutes: 0, flag: 255 })));

  // C++ sends time[col][row] - normalise to a full 9 x 8 grid.
  const normaliseGrid = (raw: unknown): ScheduleCell[][] => {
    const grid = emptyGrid();
    if (!Array.isArray(raw)) return grid;
    for (let col = 0; col < 9; col++) {
      const colData = (raw as unknown[])[col];
      if (!Array.isArray(colData)) continue;
      for (let row = 0; row < 8; row++) {
        const cell = (colData as unknown[])[row] as Partial<ScheduleCell> | undefined;
        if (!cell) continue;
        grid[col][row] = {
          hours: Number(cell.hours ?? 0) || 0,
          minutes: Number(cell.minutes ?? 0) || 0,
          flag: Number(cell.flag ?? 255),
        };
      }
    }
    return grid;
  };

  const timeText = (cell: ScheduleCell): string =>
    `${String(cell.hours).padStart(2, '0')}:${String(cell.minutes).padStart(2, '0')}`;

  /** Desktop rule: flag 0/1 means the cell holds a time, anything else is empty. */
  const cellInUse = (cell: ScheduleCell): boolean => cell.flag === 0 || cell.flag === 1;

  const openScheduleEditor = async (item: SchedulePoint) => {
    const index = scheduleIndexOf(item.scheduleId);
    if (!selectedDevice || index < 0) return;
    setPopupCell(null);
    setEditingCell(null);
    setTimeWarning(null);
    setTimeLoading(true);
    try {
      const response = await fetch(
        `${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/schedules/${index}/times`
      );
      if (!response.ok) {
        throw new Error(`HTTP error! status: ${response.status} ${await response.text()}`);
      }
      const result = await response.json();
      setTimeDialog({
        schedule: item,
        time: normaliseGrid(result.time),
        label: typeof result.label === 'string' && result.label.trim() ? result.label : undefined,
      });
    } catch (err) {
      LogUtil.Error('[Schedules] time table fetch failed:', err);
      setError(err instanceof Error ? err.message : 'Failed to load schedule times');
    } finally {
      setTimeLoading(false);
    }
  };

  const closeTimeDialog = () => {
    if (timeSaving) return;
    setTimeDialog(null);
    setTimeEditCell(null);
    setTimeWarning(null);
    setClearConfirmOpen(false);
  };

  /** Push the whole 9 x 8 grid to the device (PUT .../schedules/:index/times). */
  const saveTimeGrid = async (grid: ScheduleCell[][]): Promise<boolean> => {
    const dialog = timeDialog;
    const schedule = dialog?.schedule;
    const index = scheduleIndexOf(schedule?.scheduleId);
    if (!schedule || !selectedDevice || index < 0) return false;

    setTimeSaving(true);
    try {
      const response = await fetch(
        `${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/schedules/${index}/times`,
        {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ time: grid }),
        }
      );
      if (!response.ok) {
        throw new Error(`HTTP error! status: ${response.status} ${await response.text()}`);
      }
      setTimeDialog({ schedule, time: grid, label: dialog?.label });
      return true;
    } catch (err) {
      LogUtil.Error('[Schedules] time table save failed:', err);
      setTimeWarning(err instanceof Error ? err.message : 'Failed to save schedule times');
      return false;
    } finally {
      setTimeSaving(false);
    }
  };

  /** Commit the inline time editor for one cell, applying the desktop flag rules. */
  const commitTimeCell = async () => {
    const cellEdit = timeEditCell;
    const dialog = timeDialog;
    setTimeEditCell(null);
    if (!cellEdit || !dialog) return;

    const match = /^(\d{1,2}):(\d{2})$/.exec(cellEdit.value.trim());
    const hours = match ? parseInt(match[1], 10) : 0;
    const minutes = match ? parseInt(match[2], 10) : 0;
    if (!match || hours > 23 || minutes > 59) {
      setTimeWarning('Enter the time as HH:MM (hours 0-23, minutes 0-59).');
      return;
    }

    const { col, row } = cellEdit;

    // The desktop refuses a time that is not later than the rows above it.
    if (row > 0 && !(hours === 0 && minutes === 0)) {
      for (let i = 0; i < row; i++) {
        const prev = dialog.time[col][i];
        if (!cellInUse(prev)) continue;
        if (hours * 60 + minutes <= prev.hours * 60 + prev.minutes) {
          setTimeWarning('The time is not increasing!');
          return;
        }
      }
    }

    const grid = dialog.time.map(column => column.map(c => ({ ...c })));
    grid[col][row] = { hours, minutes, flag: 255 };
    const isMidnight = hours === 0 && minutes === 0;
    if (isMidnight && (row === 0 || row === 1)) {
      grid[col][row].flag = row % 2 === 0 ? 1 : 0;
    } else if (isMidnight) {
      grid[col][row].flag = 255;
    } else {
      grid[col][row].flag = row % 2 === 0 ? 1 : 0;
    }

    setTimeWarning(null);
    await saveTimeGrid(grid);
  };

  /** "Copy To Monday-Friday": copy Monday's column into Tuesday..Friday. */
  const copyMondayToFriday = async () => {
    if (!timeDialog) return;
    const grid = timeDialog.time.map(column => column.map(c => ({ ...c })));
    for (let row = 0; row < 8; row++) {
      for (let col = 1; col <= 4; col++) {
        grid[col][row] = { ...grid[0][row] };
      }
    }
    setTimeWarning(null);
    await saveTimeGrid(grid);
  };

  /** "Clear Schedule": every cell empty, all times 00:00 (confirmed first). */
  const clearSchedule = async () => {
    if (!timeDialog) return;
    setClearConfirmOpen(false);
    setTimeWarning(null);
    await saveTimeGrid(emptyGrid());
  };

  // Sub Panel Zone Schedule (desktop: OnBnClickedButtonWeeklysubPanelScheduleEdit -> CBacnetTstatSchedule)
  const [zoneOpen, setZoneOpen] = useState(false);
  const [zoneLoading, setZoneLoading] = useState(false);
  const [zoneRows, setZoneRows] = useState<Array<Record<string, unknown>>>([]);
  const [zoneError, setZoneError] = useState<string | null>(null);

  const openZoneWindow = async () => {
    if (!selectedDevice) return;
    setZoneOpen(true);
    setZoneLoading(true);
    setZoneError(null);
    try {
      const response = await fetch(
        `${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/tstat-schedules`
      );
      if (!response.ok) {
        throw new Error(`HTTP error! status: ${response.status} ${await response.text()}`);
      }
      const result = await response.json();
      setZoneRows(Array.isArray(result.data) ? result.data : []);
    } catch (err) {
      LogUtil.Error('[Schedules] sub panel zone schedules fetch failed:', err);
      setZoneError(err instanceof Error ? err.message : 'Failed to load sub panel zone schedules');
      setZoneRows([]);
    } finally {
      setZoneLoading(false);
    }
  };

  // Render helpers shared by the editable columns
  const renderTextCell = (item: SchedulePoint, field: TextField) => {
    if (isEmptyRow(item)) return <TableCellLayout />;
    const isEditing = editingCell?.scheduleId === item.scheduleId && editingCell?.field === field;
    const value = (field === 'description' ? item.description : item.label) ?? '';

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
            <Text size={200} weight="regular">{value}</Text>
          </div>
        )}
      </TableCellLayout>
    );
  };

  const renderListCell = (item: SchedulePoint, field: ListField, text: string) => (
    <TableCellLayout>
      {!isEmptyRow(item) && (
        <div
          className={styles.editableCell}
          onDoubleClick={(e) => openPopup(e, item, field)}
          title="Double-click to edit"
        >
          <Text size={200} weight="regular">{text}</Text>
        </div>
      )}
    </TableCellLayout>
  );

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
      renderCell: (item) => renderTextCell(item, 'description'),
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
      renderCell: (item) => renderListCell(item, 'outputField', onOffText(item.outputField)),
    }),

    // 5. Holiday1 (override_1 holiday label)
    createTableColumn<SchedulePoint>({
      columnId: 'holiday1',
      renderHeaderCell: () => (
        <span>Holiday1</span>
      ),
      renderCell: (item) => renderListCell(item, 'holiday1', item.holiday1 || ''),
    }),

    // 6. State1 (override_1_value -> OFF / ON)
    createTableColumn<SchedulePoint>({
      columnId: 'status1',
      renderHeaderCell: () => (
        <div className={styles.headerCell}>
          <span>State1</span>
        </div>
      ),
      renderCell: (item) => renderListCell(item, 'status1', onOffText(item.status1)),
    }),

    // 7. Holiday2 (override_2 holiday label)
    createTableColumn<SchedulePoint>({
      columnId: 'holiday2',
      renderHeaderCell: () => (
        <span>Holiday2</span>
      ),
      renderCell: (item) => renderListCell(item, 'holiday2', item.holiday2 || ''),
    }),

    // 8. State2 (override_2_value -> OFF / ON)
    createTableColumn<SchedulePoint>({
      columnId: 'status2',
      renderHeaderCell: () => (
        <div className={styles.headerCell}>
          <span>State2</span>
        </div>
      ),
      renderCell: (item) => renderListCell(item, 'status2', onOffText(item.status2)),
    }),

    // 9. Label (C++ label)
    createTableColumn<SchedulePoint>({
      columnId: 'label',
      renderHeaderCell: () => (
        <span>Label</span>
      ),
      renderCell: (item) => renderTextCell(item, 'label'),
    }),

    // 10. Action - opens the edit dialog for this schedule
    createTableColumn<SchedulePoint>({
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
              title={`Edit ${item.scheduleId ?? 'schedule'}`}
              onClick={(event) => {
                event.preventDefault();
                event.stopPropagation();
                openScheduleEditor(item);
              }}
            >
              Edit
            </Link>
          )}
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

                  {/* Sub Panel Zone Schedule (desktop: CBacnetTstatSchedule dialog) */}
                  <button
                    className={styles.toolbarButton}
                    onClick={() => void openZoneWindow()}
                    title="Sub Panel Zone Schedule"
                    aria-label="Sub Panel Zone Schedule"
                  >
                    <span>Sub Panel Zone Schedule</span>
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

      {/* Popup list editor for Output / State1 / State2 (OFF-ON) and Holiday1 / Holiday2 */}
      {popupCell && popupSchedule && (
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

      {/* Loading overlay while the weekly time table is fetched */}
      {timeLoading && (
        <div className={styles.modalOverlay}>
          <div className={styles.modal}>
            <div className={styles.modalBody}>
              <div className={styles.loadingBar}>
                <Spinner size="tiny" />
                <Text size={200}>Loading schedule times...</Text>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Edit Schedule window (desktop: CBacnetScheduleTime) - weekly time table */}
      {timeDialog && (
        <div className={styles.modalOverlay} onMouseDown={closeTimeDialog}>
          <div
            className={`${styles.modal} ${styles.modalTime}`}
            role="dialog"
            aria-modal="true"
            aria-label={`Edit Schedule ${timeDialog.label || timeDialog.schedule.label || timeDialog.schedule.scheduleId || ''}`}
            onMouseDown={(e) => e.stopPropagation()}
          >
            <div className={styles.modalHeader}>
              <span>{timeDialog.label || timeDialog.schedule.label || timeDialog.schedule.scheduleId}</span>
              <button className={styles.modalClose} onClick={closeTimeDialog} aria-label="Close">×</button>
            </div>
            <div className={styles.modalBody}>
              {timeWarning && (
                <div className={styles.errorNotice}>
                  <ErrorCircleRegular className={styles.iconError} />
                  <Text className={styles.textError}>{timeWarning}</Text>
                </div>
              )}
              <table className={styles.timeTable}>
                <thead>
                  <tr>
                    <th className={styles.timeRowHead}></th>
                    {DAY_LABELS.map(day => (
                      <th key={day}>{day}</th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {Array.from({ length: 8 }, (_, row) => (
                    <tr key={row} className={row % 2 === 0 ? styles.timeRowOn : styles.timeRowOff}>
                      <td className={styles.timeRowHead}>{row % 2 === 0 ? 'ON' : 'OFF'}</td>
                      {DAY_LABELS.map((day, col) => {
                        const cell = timeDialog.time[col][row];
                        const isEditing = timeEditCell?.col === col && timeEditCell?.row === row;
                        return (
                          <td
                            key={day}
                            className={styles.timeCell}
                            onClick={() => {
                              if (timeSaving || isEditing) return;
                              setTimeWarning(null);
                              setTimeEditCell({ col, row, value: cellInUse(cell) ? timeText(cell) : '' });
                            }}
                            title="Click to edit the time"
                          >
                            {isEditing ? (
                              <input
                                className={styles.timeInput}
                                type="text"
                                autoFocus
                                value={timeEditCell?.value ?? ''}
                                placeholder="HH:MM"
                                onChange={(e) => setTimeEditCell({ col, row, value: e.target.value })}
                                onBlur={() => void commitTimeCell()}
                                onKeyDown={(e) => {
                                  if (e.key === 'Enter') {
                                    e.preventDefault();
                                    void commitTimeCell();
                                  } else if (e.key === 'Escape') {
                                    e.preventDefault();
                                    setTimeEditCell(null);
                                  }
                                }}
                                disabled={timeSaving}
                              />
                            ) : cellInUse(cell) ? (
                              timeText(cell)
                            ) : (
                              ''
                            )}
                          </td>
                        );
                      })}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className={styles.modalFooter}>
              <button className={styles.secondaryButton} onClick={() => void copyMondayToFriday()} disabled={timeSaving}>
                Copy To Monday-Friday
              </button>
              {clearConfirmOpen ? (
                <span className={styles.inlineConfirm}>
                  <span className={styles.inlineConfirmText}>Clear the schedule?</span>
                  <button
                    className={styles.inlineConfirmYes}
                    onClick={() => void clearSchedule()}
                    disabled={timeSaving}
                    autoFocus
                  >
                    Yes
                  </button>
                  <button
                    className={styles.inlineConfirmNo}
                    onClick={() => setClearConfirmOpen(false)}
                    disabled={timeSaving}
                  >
                    No
                  </button>
                </span>
              ) : (
                <button className={styles.secondaryButton} onClick={() => setClearConfirmOpen(true)} disabled={timeSaving}>
                  Clear Schedule
                </button>
              )}
              <span className={styles.footerSpacer} />
              <button className={styles.primaryButton} onClick={closeTimeDialog} disabled={timeSaving}>
                {timeSaving ? 'Saving...' : 'Close'}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Sub Panel Zone Schedule window (desktop: CBacnetTstatSchedule) */}
      {zoneOpen && (
        <div className={styles.modalOverlay} onMouseDown={() => setZoneOpen(false)}>
          <div
            className={`${styles.modal} ${styles.modalWide}`}
            role="dialog"
            aria-modal="true"
            aria-label="Sub Panel Zone Schedule"
            onMouseDown={(e) => e.stopPropagation()}
          >
            <div className={styles.modalHeader}>
              <span>Sub Panel Zone Schedule</span>
              <button className={styles.modalClose} onClick={() => setZoneOpen(false)} aria-label="Close">×</button>
            </div>
            <div className={styles.modalBody}>
              {zoneError && (
                <div className={styles.errorNotice}>
                  <ErrorCircleRegular className={styles.iconError} />
                  <Text className={styles.textError}>{zoneError}</Text>
                </div>
              )}
              {zoneLoading && (
                <div className={styles.loadingBar}>
                  <Spinner size="tiny" />
                  <Text size={200}>Loading sub panel zone schedules...</Text>
                </div>
              )}
              {!zoneLoading && !zoneError && zoneRows.length === 0 && (
                <Text size={200}>No sub panel zone schedules for this device.</Text>
              )}
              {!zoneLoading && zoneRows.length > 0 && (
                <table className={styles.zoneTable}>
                  <thead>
                    <tr>
                      <th>Tstat</th>
                      <th>Schedule</th>
                      <th>Name</th>
                      <th>Day</th>
                      <th>Night</th>
                      <th>Awake</th>
                      <th>Away</th>
                      <th>Sleep</th>
                      <th>Temp</th>
                      <th>Online</th>
                    </tr>
                  </thead>
                  <tbody>
                    {zoneRows.map((row, idx) => (
                      <tr key={idx}>
                        <td>{String(row.tstatId ?? row.tstatIndex ?? '')}</td>
                        <td>{String(row.scheduleId ?? row.schedule ?? '')}</td>
                        <td>{String(row.name ?? '')}</td>
                        <td>{String(row.daySetpoint ?? '')}</td>
                        <td>{String(row.nightSetpoint ?? '')}</td>
                        <td>{String(row.awakeSetpoint ?? '')}</td>
                        <td>{String(row.awaySetpoint ?? '')}</td>
                        <td>{String(row.sleepSetpoint ?? '')}</td>
                        <td>{String(row.tempSetpoint ?? '')}</td>
                        <td>{row.onlineStatus ? 'ONLINE' : 'OFFLINE'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};

export default SchedulesPage;