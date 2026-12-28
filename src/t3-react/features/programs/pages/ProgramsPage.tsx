/**
 * Programs Page - Azure Portal Complete Sample
 *
 * Complete Azure Portal blade layout matching Inputs/Outputs/Variables pattern
 * Based on C++ BacnetProgram.cpp structure:
 * - 7 columns: Program, Full Label, Status, Auto/Manual, Size, Execution time, Label
 * - Status: ON/OFF
 * - Auto/Manual toggle
 * - Inline editing for labels
 *
 * C++ Reference: T3000-Source/T3000/BacnetProgram.cpp
 * - Column 0: PROGRAM_NUM (checkbox)
 * - Column 1: PROGRAM_FULL_LABLE (edit)
 * - Column 2: PROGRAM_STATUS (ON/OFF combobox)
 * - Column 3: PROGRAM_AUTO_MANUAL (Auto/Manual combobox)
 * - Column 4: PROGRAM_SIZE_LIST (readonly)
 * - Column 5: PROGRAM_RUN_STATUS (readonly)
 * - Column 6: PROGRAM_LABEL (edit)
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
  Button,
  Text,
  Badge,
  Switch,
  Tooltip,
} from '@fluentui/react-components';
import { isAutoMode } from '@t3-shared/utils/autoManual';
import {
  ArrowSyncRegular,
  ArrowClockwiseRegular,
  SearchRegular,
  ErrorCircleRegular,
  InfoRegular,
  CodeRegular,
  SaveRegular,
} from '@fluentui/react-icons';
import { useDeviceTreeStore } from '../../devices/store/deviceTreeStore';
import { API_BASE_URL } from '@t3-react/config/constants';
import { PanelDataRefreshService } from '@t3-react/shared/services/panelDataRefreshService';
import { useStatusBarStore } from '@t3-react/store/statusBarStore';
import { ProgrammingDrawer } from '../components/ProgrammingDrawer';
import styles from './ProgramsPage.module.css';
import { useRegisterCsvHandlers } from '@t3-react/shared/context/CsvOperationsContext';
import { exportToCsv, parseCsvFile, mapCsvToObjects } from '@t3-react/shared/utils/csvUtils';
import LogUtil from '@hvac/Util/LogUtil';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';

// Types based on Rust entity (programs.rs) and C++ BacnetProgram structure
interface ProgramPoint {
  serialNumber: number;
  programId?: string;
  switchNode?: string;
  programLabel?: string;
  programList?: string;
  programSize?: string;
  programPointer?: string;
  programStatus?: string;
  autoManual?: string;
}

/** `BAC_PROGRAM_ITEM_COUNT` in T3000 - the device holds sixteen programs. */
const PROGRAM_SLOTS = 16;

/**
 * The device's run time for a program, in the words the desktop grid uses
 * (BacnetProgram.cpp: `com_prg >= 50` is its "endless loop" mark, everything else is a millisecond count).
 */
function executionTimeText(value: string | undefined): string {
  const text = (value ?? '').trim();
  if (text === '') {
    return '';
  }
  if (text.toLowerCase() === 'endless loop') {
    return 'Endless Loop';
  }
  const ms = parseInt(text, 10);
  if (!Number.isFinite(ms)) {
    return '';
  }
  return ms >= 50 ? 'Endless Loop' : `${ms} ms`;
}

/** Auto or Manual in one word: the switch alone does not say which side is which. */
const autoManualText = (value: string | undefined): string => ((isAutoMode(value) ?? true) ? 'Auto' : 'Manual');

export const ProgramsPage: React.FC = () => {
  // [DISABLED] Auto-switch-to-next-device on scroll — commented out for now.
  // const { selectedDevice, treeData, selectDevice, getNextDevice, getFilteredDevices } = useDeviceTreeStore();
  const { selectedDevice, treeData, selectDevice, getFilteredDevices } = useDeviceTreeStore();

  const [programs, setPrograms] = useState<ProgramPoint[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [autoRefreshed, setAutoRefreshed] = useState(false);
  const [dbChecked, setDbChecked] = useState(false);
  const deviceRefreshedRef = useRef<number | null>(null);

  // Programming drawer state
  const [isProgrammingOpen, setIsProgrammingOpen] = useState(false);
  const [selectedProgramForProgramming, setSelectedProgramForProgramming] = useState<ProgramPoint | null>(null);

  // Status bar messages
  const setMessage = useStatusBarStore((state) => state.setMessage);
  const setDeviceLabel = useStatusBarStore((state) => state.setDeviceLabel);

  // Set device info on the status bar whenever the selected device changes
  useEffect(() => {
    if (selectedDevice) {
      setDeviceLabel(selectedDevice.nameShowOnTree, selectedDevice.serialNumber, selectedDevice.panelId);
    }
  }, [selectedDevice?.serialNumber, selectedDevice?.nameShowOnTree, selectedDevice?.panelId, setDeviceLabel]);

  // Auto-scroll feature state
  const scrollContainerRef = useRef<HTMLDivElement>(null);
  // [DISABLED] Auto-switch-to-next-device on scroll — commented out for now.
  // const [isLoadingNextDevice, setIsLoadingNextDevice] = useState(false);
  // const isAtBottomRef = useRef(false);

  // Auto-select first device on page load if no device is selected
  useEffect(() => {
    if (!selectedDevice && treeData.length > 0) {
      const filteredDevices = getFilteredDevices();
      if (filteredDevices.length > 0) {
        selectDevice(filteredDevices[0]);
      }
    }
  }, [selectedDevice, treeData, selectDevice, getFilteredDevices]);

  // Fetch programs for selected device
  const fetchPrograms = useCallback(async () => {
    if (!selectedDevice) {
      setPrograms([]);
      return;
    }

    setLoading(true);
    setError(null);

    try {
      const url = `${API_BASE_URL}/api/t3_device/devices/${selectedDevice.serialNumber}/programs`;
      const response = await fetch(url);

      if (!response.ok) {
        throw new Error(`Failed to fetch programs: ${response.statusText}`);
      }

      const data = await response.json();
      setPrograms(data.programs || []);
    } catch (err) {
      const errorMessage = err instanceof Error ? err.message : 'Failed to load programs';
      setError(errorMessage);
      LogUtil.Error('Error fetching programs:', err);
      // DON'T clear programs on database fetch error - preserve what we have
    } finally {
      setLoading(false);
      setDbChecked(true);
    }
  }, [selectedDevice]);

  useEffect(() => {
    fetchPrograms();
  }, [fetchPrograms]);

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

      try {
        // Check if database has program data
        if (programs.length > 0) {
          setAutoRefreshed(true);
          return;
        }

        setMessage('Loading programs...', 'info');
        const result = await PanelDataRefreshService.refreshAllPrograms(selectedDevice.serialNumber);
        setMessage(`Synced ${result.itemCount} programs`, 'success');

        // Reload from database (data already saved by service)
        await fetchPrograms();
        setAutoRefreshed(true);
      } catch (error) {
        const errorMsg = error instanceof Error ? error.message : 'Failed to load programs';
        LogUtil.Error('[ProgramsPage] Auto-refresh failed:', error);
        setMessage(`${errorMsg}`, 'error');
        // Don't reload from database on error - preserve existing programs
        setAutoRefreshed(true); // Mark as attempted to prevent retry loops
      }
    };

    checkAndRefresh();
  }, [dbChecked, loading, selectedDevice, autoRefreshed, fetchPrograms, programs.length]);

  // Handlers
  // Refresh all programs from device (Trigger #2: Manual "Refresh from Device" button)
  const handleRefreshFromDevice = async () => {
    if (!selectedDevice) return;

    setRefreshing(true);
    setMessage('Refreshing programs...', 'info');
    try {
      const result = await PanelDataRefreshService.refreshAllPrograms(selectedDevice.serialNumber);
      setMessage(`Synced ${result.itemCount} programs`, 'success');

      // Reload from database (data already saved by service)
      await fetchPrograms();
    } catch (error) {
      const errorMsg = error instanceof Error ? error.message : 'Failed to refresh from device';
      LogUtil.Error('[ProgramsPage] Failed to refresh from device:', error);
      setError(errorMsg);
      setMessage('Refresh failed', 'error');
      // Don't call fetchPrograms() on error - preserve existing programs in UI
    } finally {
      setRefreshing(false);
    }
  };

  usePageRefresh(handleRefreshFromDevice);

  const handleExport = () => {
    if (programs.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<ProgramPoint>[] = [
      { header: 'Program', accessor: p => p.programId },
      { header: 'Full Label', accessor: p => p.programLabel },
      { header: 'Status', accessor: p => p.programStatus },
      { header: 'Auto/Manual', accessor: p => p.autoManual },
      { header: 'Size', accessor: p => p.programSize },
      { header: 'Execution Time', accessor: p => executionTimeText(p.programPointer) },
      { header: 'Label', accessor: p => p.programList },
    ];
    exportToCsv(programs, csvColumns, `programs_${selectedDevice?.serialNumber || 'export'}.csv`);
  };

  const handleImport = async (file: File) => {
    const { headers, rows } = await parseCsvFile(file);
    if (rows.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<ProgramPoint>[] = [
      { header: 'Program', accessor: p => p.programId, setter: (p, v) => { p.programId = v; } },
      { header: 'Full Label', accessor: p => p.programLabel, setter: (p, v) => { p.programLabel = v; } },
      { header: 'Status', accessor: p => p.programStatus, setter: (p, v) => { p.programStatus = v; } },
      { header: 'Auto/Manual', accessor: p => p.autoManual, setter: (p, v) => { p.autoManual = v; } },
      { header: 'Size', accessor: p => p.programSize, setter: (p, v) => { p.programSize = v; } },
      { header: 'Execution Time', accessor: p => executionTimeText(p.programPointer), setter: (p, v) => { p.programPointer = v; } },
      { header: 'Label', accessor: p => p.programList, setter: (p, v) => { p.programList = v; } },
    ];
    const imported = mapCsvToObjects(headers, rows, csvColumns, () => ({ serialNumber: selectedDevice?.serialNumber || 0 } as ProgramPoint));
    setPrograms(imported);
  };

  // Register CSV export/import handlers with global context (Tools menu)
  useRegisterCsvHandlers(handleExport, handleImport);

  // [DISABLED] Auto-scroll handlers — commented out for now.
  /*
  const loadNextDevice = useCallback(async () => {
    const nextDevice = getNextDevice();
    if (!nextDevice) return;
    setIsLoadingNextDevice(true);
    selectDevice(nextDevice);
    setTimeout(() => setIsLoadingNextDevice(false), 500);
  }, [getNextDevice, selectDevice]);

  const handleScroll = useCallback((e: React.UIEvent<HTMLDivElement>) => {
    if (isLoadingNextDevice || loading) return;
    const target = e.currentTarget;
    const scrollBottom = target.scrollHeight - target.scrollTop - target.clientHeight;
    const isAtBottom = scrollBottom <= 1;
    if (isAtBottom && programs.length > 0) {
      isAtBottomRef.current = true;
    } else {
      isAtBottomRef.current = false;
    }
  }, [isLoadingNextDevice, loading, programs.length]);

  const handleWheel = useCallback((e: React.WheelEvent<HTMLDivElement>) => {
    if (isLoadingNextDevice || loading || programs.length === 0) return;
    if (e.deltaY > 0 && isAtBottomRef.current) {
      isAtBottomRef.current = false;
      loadNextDevice();
    }
  }, [isLoadingNextDevice, loading, programs.length, loadNextDevice]);
  */

  useEffect(() => {
    if (selectedDevice && scrollContainerRef.current) {
      scrollContainerRef.current.scrollTo({
        top: 0,
        behavior: 'auto'
      });
    }
  }, [selectedDevice]);

  // Inline editing handlers
  const handleCellDoubleClick = (item: ProgramPoint, field: string, currentValue: string) => {
    setEditingCell({ serialNumber: item.serialNumber, programId: item.programId || '', field });
    setEditValue(currentValue || '');
  };

  const handleEditSave = async () => {
    if (!editingCell || !editValue.trim()) {
      setEditingCell(null);
      return;
    }

    setIsSaving(true);
    try {
      // Update local state optimistically
      setPrograms(prevPrograms =>
        prevPrograms.map(program =>
          program.serialNumber === editingCell.serialNumber &&
          program.programId === editingCell.programId
            ? { ...program, [editingCell.field]: editValue }
            : program
        )
      );

      setEditingCell(null);
      // TODO: Call API to update program
    } catch (error) {
      LogUtil.Error('Failed to update:', error);
    } finally {
      setIsSaving(false);
    }
  };

  const handleEditCancel = () => {
    setEditingCell(null);
    setEditValue('');
  };

  const handleEditKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      handleEditSave();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      handleEditCancel();
    }
  };

  const [searchQuery, setSearchQuery] = useState('');
  const [editingCell, setEditingCell] = useState<{ serialNumber: number; programId: string; field: string } | null>(null);
  const [editValue, setEditValue] = useState('');
  const [isSaving, setIsSaving] = useState(false);

  const handleSearchChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    setSearchQuery(e.target.value);
  };

  // Controlled sort state for asc→desc→clear
  const [sortState, setSortState] = useState<{ sortColumn: string; sortDirection: 'ascending' | 'descending' } | undefined>();
  const [sortKey, setSortKey] = useState(0);
  const prevSortRef = React.useRef<{ sortColumn: string; sortDirection: string } | undefined>();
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

  const handleOpenProgramming = useCallback((program: ProgramPoint) => {
    if (!program.programId) return;
    setSelectedProgramForProgramming(program);
    setIsProgrammingOpen(true);
  }, []);

  // Display data with search filtering
  const displayPrograms = React.useMemo(() => {
    let filtered = programs;
    if (searchQuery.trim() && programs.length > 0) {
      const q = searchQuery.toLowerCase();
      filtered = programs.filter(p =>
        (p.programLabel || '').toLowerCase().includes(q) ||
        String(p.programId || '').toLowerCase().includes(q) ||
        (p.programList || '').toLowerCase().includes(q)
      );
    }
    if (programs.length === 0) {
      return Array(PROGRAM_SLOTS).fill(null).map(() => ({
        serialNumber: selectedDevice?.serialNumber || 0,
        programId: '', switchNode: '', programLabel: '', programList: '',
        programSize: '', programPointer: '', programStatus: '', autoManual: '',
      }));
    }
    return filtered;
  }, [programs, selectedDevice, searchQuery]);

  // Helper to identify empty rows
  const isEmptyRow = (item: ProgramPoint) => !item.programId && programs.length === 0;

  // Column definitions matching C++ BacnetProgram: Program, Full Label, Status, Auto/Manual, Size, Execution time, Label
  const columns: TableColumnDefinition<ProgramPoint>[] = [
    // 1. Program (ID) with refresh icon
    createTableColumn<ProgramPoint>({
      columnId: 'program',
      compare: (a, b) => new Intl.Collator(undefined, { numeric: true }).compare(String(a.programId || ''), String(b.programId || '')),
      renderHeaderCell: () => <span>Program</span>,
      renderCell: (item) => {
        if (isEmptyRow(item)) {
          return <TableCellLayout></TableCellLayout>;
        }

        return (
          <TableCellLayout>
            <div style={{ display: 'flex', alignItems: 'center' }}>
              <Text size={200} weight="regular">{item.programId || ''}</Text>
            </div>
          </TableCellLayout>
        );
      },
    }),
    // 2. Full Label (editable)
    createTableColumn<ProgramPoint>({
      columnId: 'fullLabel',
      compare: (a, b) => new Intl.Collator(undefined, { numeric: true }).compare(String(a.programLabel || ''), String(b.programLabel || '')),
      renderHeaderCell: () => <span>Full Label</span>,
      renderCell: (item) => {
        if (isEmptyRow(item)) {
          return <TableCellLayout></TableCellLayout>;
        }

        const isEditing = editingCell?.serialNumber === item.serialNumber &&
                          editingCell?.programId === item.programId &&
                          editingCell?.field === 'programLabel';

        return (
          <TableCellLayout>
            {isEditing ? (
              <div className={styles.editInputContainer} onDoubleClick={(e) => e.stopPropagation()}>
                <input
                  type="text"
                  className={`${styles.editInput} ${styles.flex1}`}
                  value={editValue}
                  onChange={(e) => setEditValue(e.target.value)}
                  onBlur={handleEditSave}
                  onKeyDown={handleEditKeyDown}
                  autoFocus
                  disabled={isSaving}
                  placeholder="Enter full label"
                  aria-label="Edit full label"
                />
                <button
                  onClick={(e) => {
                    e.stopPropagation();
                    void handleEditSave();
                  }}
                  disabled={isSaving}
                  className={styles.saveButton}
                  title="Save"
                >
                  <SaveRegular className={styles.iconMedium} />
                </button>
              </div>
            ) : (
              <div
                className={styles.editableCell}
                onDoubleClick={(e) => {
                  // Editing this cell must not also open the Control Basic drawer (the row handles that).
                  e.stopPropagation();
                  handleCellDoubleClick(item, 'programLabel', item.programLabel ?? '');
                }}
                title="Double-click to edit"
              >
                <Text size={200} weight="regular">{item.programLabel ?? ''}</Text>
              </div>
            )}
          </TableCellLayout>
        );
      },
    }),
    // 3. Status (ON/OFF)
    createTableColumn<ProgramPoint>({
      columnId: 'status',
      compare: (a, b) => new Intl.Collator(undefined, { numeric: true }).compare(String(a.programStatus || ''), String(b.programStatus || '')),
      renderHeaderCell: () => <span>Status</span>,
      renderCell: (item) => {
        if (isEmptyRow(item)) {
          return <TableCellLayout></TableCellLayout>;
        }

        const isOn = item.programStatus?.toLowerCase() === 'on' || item.programStatus === '1';

        const handleToggle = () => {
          const newValue = !isOn ? 'ON' : 'OFF';

          setPrograms(prevPrograms =>
            prevPrograms.map(program =>
              program.serialNumber === item.serialNumber && program.programId === item.programId
                ? { ...program, programStatus: newValue }
                : program
            )
          );
          // TODO: Call API to update status
        };

        return (
          <TableCellLayout>
            <Badge
              appearance="filled"
              color={isOn ? 'success' : 'warning'}
              style={{ cursor: 'pointer' }}
              onClick={handleToggle}
            >
              {isOn ? 'ON' : 'OFF'}
            </Badge>
          </TableCellLayout>
        );
      },
    }),
    // 4. Auto/Manual
    createTableColumn<ProgramPoint>({
      columnId: 'autoManual',
      compare: (a, b) => autoManualText(a.autoManual).localeCompare(autoManualText(b.autoManual)),
      renderHeaderCell: () => (
        <div style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
          <span>Auto/Manual</span>
        </div>
      ),
      renderCell: (item) => {
        if (isEmptyRow(item)) {
          return <TableCellLayout></TableCellLayout>;
        }

        const isAuto = isAutoMode(item.autoManual) ?? true;

        const handleToggle = () => {
          const newValue = isAuto ? 'Manual' : 'Auto';

          setPrograms(prevPrograms =>
            prevPrograms.map(program =>
              program.serialNumber === item.serialNumber && program.programId === item.programId
                ? { ...program, autoManual: newValue }
                : program
            )
          );
          // TODO: Call API to update Auto/Man
        };

        return (
          <TableCellLayout>
            <div
              onClick={handleToggle}
              title={`Auto/Manual: ${autoManualText(item.autoManual)}`}
              style={{ cursor: 'pointer', display: 'flex', alignItems: 'center' }}
            >
              <Switch
                checked={!isAuto}
                style={{ transform: 'scale(0.8)' }}
              />
            </div>
          </TableCellLayout>
        );
      },
    }),
    // 5. Size
    createTableColumn<ProgramPoint>({
      columnId: 'size',
      compare: (a, b) => { const av = parseFloat(a.programSize || '0'); const bv = parseFloat(b.programSize || '0'); return av - bv; },
      renderHeaderCell: () => <span>Size</span>,
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (item.programSize || '0')}
        </TableCellLayout>
      ),
    }),
    // 6. Execution time (Run Status) - the device's millisecond count, in the desktop grid's words
    createTableColumn<ProgramPoint>({
      columnId: 'executionTime',
      compare: (a, b) => (parseInt(a.programPointer || '0', 10) || 0) - (parseInt(b.programPointer || '0', 10) || 0),
      renderHeaderCell: () => (
        <div style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
          <span>Execution Time</span>
        </div>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && executionTimeText(item.programPointer)}
        </TableCellLayout>
      ),
    }),
    // 7. Label (short label, editable)
    createTableColumn<ProgramPoint>({
      columnId: 'label',
      compare: (a, b) => new Intl.Collator(undefined, { numeric: true }).compare(String(a.programList || ''), String(b.programList || '')),
      renderHeaderCell: () => <span>Label</span>,
      renderCell: (item) => {
        if (isEmptyRow(item)) {
          return <TableCellLayout></TableCellLayout>;
        }

        const isEditing = editingCell?.serialNumber === item.serialNumber &&
                          editingCell?.programId === item.programId &&
                          editingCell?.field === 'programList';

        return (
          <TableCellLayout>
            {isEditing ? (
              <div className={styles.editInputContainer} onDoubleClick={(e) => e.stopPropagation()}>
                <input
                  type="text"
                  className={`${styles.editInput} ${styles.flex1}`}
                  value={editValue}
                  onChange={(e) => setEditValue(e.target.value)}
                  onBlur={handleEditSave}
                  onKeyDown={handleEditKeyDown}
                  autoFocus
                  disabled={isSaving}
                  placeholder="Enter label"
                  aria-label="Edit label"
                />
                <button
                  onClick={(e) => {
                    e.stopPropagation();
                    void handleEditSave();
                  }}
                  disabled={isSaving}
                  className={styles.saveButton}
                  title="Save"
                >
                  <SaveRegular className={styles.iconMedium} />
                </button>
              </div>
            ) : (
              <div
                className={styles.editableCell}
                onDoubleClick={(e) => {
                  // Editing this cell must not also open the Control Basic drawer (the row handles that).
                  e.stopPropagation();
                  handleCellDoubleClick(item, 'programList', item.programList || '');
                }}
                title="Double-click to edit"
              >
                <Text size={200} weight="regular">{item.programList || ''}</Text>
              </div>
            )}
          </TableCellLayout>
        );
      },
    }),
    // 8. Programming column (last position): the row's way into the Control Basic editor.
    //    The row's double-click opens the same editor, so the button is the signpost rather than the only way in.
    createTableColumn<ProgramPoint>({
      columnId: 'programming',
      renderHeaderCell: () => <span>Edit</span>,
      renderCell: (item) => {
        if (isEmptyRow(item)) {
          return <TableCellLayout></TableCellLayout>;
        }

        const hint = `Open the Control Basic editor for program ${item.programId || ''}`;

        return (
          <TableCellLayout>
            <Tooltip content={hint} relationship="label">
              <Button
                size="small"
                appearance="subtle"
                icon={<CodeRegular />}
                aria-label={hint}
                onClick={(e) => {
                  e.stopPropagation();
                  handleOpenProgramming(item);
                }}
              >
                Edit
              </Button>
            </Tooltip>
          </TableCellLayout>
        );
      },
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
                  ERROR MESSAGE (if any)
                  ======================================== */}
              {error && (
                <div style={{ marginBottom: '12px', padding: '8px 12px', backgroundColor: '#fef6f6', borderRadius: '4px', display: 'flex', alignItems: 'center', gap: '8px' }}>
                  <ErrorCircleRegular style={{ color: '#d13438', fontSize: '16px', flexShrink: 0 }} />
                  <Text style={{ color: '#d13438', fontWeight: 500, fontSize: '13px' }}>
                    {error}
                  </Text>
                </div>
              )}

              {/* ========================================
                  TOOLBAR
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
                      placeholder="Search programs..."
                      value={searchQuery}
                      onChange={handleSearchChange}
                      spellCheck="false"
                      role="searchbox"
                      aria-label="Search programs"
                    />
                  </div>

                  {/* Refresh Button - Refresh from Device */}
                  <button
                    className={styles.toolbarButton}
                    onClick={handleRefreshFromDevice}
                    disabled={refreshing}
                    title="Refresh all programs from device"
                    aria-label="Refresh from Device"
                  >
                    <ArrowClockwiseRegular />
                    <span>{refreshing ? 'Refreshing...' : 'Refresh'}</span>
                  </button>

                  <div className={styles.toolbarSeparator} role="separator" />

                  {/* Info Button with Tooltip */}
                  <Tooltip
                    content={`Showing program points for ${selectedDevice.nameShowOnTree} (SN: ${selectedDevice.serialNumber}). This table displays all configured program logic including execution status, size, and control settings.`}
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

                  <div className={styles.toolbarSeparator} role="separator" />

                  {/* <PageSyncStatus
                    dataType="PROGRAMS"
                    serialNumber={selectedDevice.serialNumber.toString()}
                    onRefresh={handleRefreshFromDevice}
                  /> */}
                </div>
              </div>

              {/* HORIZONTAL DIVIDER */}
              <div style={{ padding: '0' }}>
                <hr className={styles.overviewHr} />
              </div>
              </>
              )}

              {/* DOCKING BODY */}
              <div className={styles.dockingBody}>

                {loading && programs.length === 0 && (
                  <div className={styles.loadingBar}>
                    <ArrowSyncRegular />
                    <Text size={200} weight="regular">Loading programs...</Text>
                  </div>
                )}

                {!selectedDevice && !loading && (
                  <div className={styles.noData}>
                    <div style={{ textAlign: 'center' }}>
                      <Text size={400} weight="semibold">No device selected</Text>
                      <br />
                      <Text size={200}>Please select a device from the tree to view programs</Text>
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
                  <DataGrid
                    key={sortKey}
                    items={displayPrograms}
                    columns={columns}
                    sortable
                    sortState={sortState}
                    onSortChange={handleSortChange}
                    resizableColumns
                    resizableColumnsOptions={{ autoFitColumns: false }}
                    /* The table spans the pane; the spare width goes to Full Label (see the .spareWidth rule),
                       never to the narrow Edit column at the end. */
                    style={{ width: '100%', border: '1px solid #d1d1d1', borderRadius: 0, backgroundColor: '#fff' }}
                    columnSizingOptions={{
                      program: { idealWidth: 84, minWidth: 60 },
                      fullLabel: { idealWidth: 280, minWidth: 120 },
                      status: { idealWidth: 96, minWidth: 60 },
                      autoManual: { idealWidth: 118, minWidth: 78 },
                      size: { idealWidth: 88, minWidth: 56 },
                      executionTime: { idealWidth: 142, minWidth: 90 },
                      label: { idealWidth: 132, minWidth: 78 },
                      programming: { idealWidth: 96, minWidth: 96 },
                    }}
                  >
                    <DataGridHeader>
                      <DataGridRow>
                        {({ renderHeaderCell }) => (
                          <DataGridHeaderCell>{renderHeaderCell()}</DataGridHeaderCell>
                        )}
                      </DataGridRow>
                    </DataGridHeader>
                    <DataGridBody<ProgramPoint>>
                      {({ item, rowId }) => (
                        <DataGridRow<ProgramPoint>
                          key={rowId}
                          onDoubleClick={() => handleOpenProgramming(item)}
                        >
                          {({ renderCell }) => (
                            <DataGridCell>{renderCell(item)}</DataGridCell>
                          )}
                        </DataGridRow>
                      )}
                    </DataGridBody>
                  </DataGrid>

                  {/* No Data Message - Show below grid when empty */}
                  {/* {programs.length === 0 && (
                    <div style={{ marginTop: '24px', textAlign: 'center', padding: '0 20px' }}>
                      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'center', gap: '8px', marginBottom: '8px' }}>
                        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg" style={{ opacity: 0.5 }}>
                          <path d="M12 2C6.48 2 2 6.48 2 12C2 17.52 6.48 22 12 22C17.52 22 22 17.52 22 12C22 6.48 17.52 2 12 2ZM12 4C16.41 4 20 7.59 20 12C20 16.41 16.41 20 12 20C7.59 20 4 16.41 4 12C4 7.59 7.59 4 12 4ZM10 8V16H14V8H10Z" fill="currentColor"/>
                        </svg>
                        <Text size={400} weight="semibold">No programs found</Text>
                      </div>
                      <Text size={300} style={{ display: 'block', marginBottom: '16px', color: '#605e5c', textAlign: 'center' }}>This device has no programs configured</Text>
                      <Button
                        appearance="subtle"
                        icon={<ArrowSyncRegular />}
                        onClick={fetchPrograms}
                        style={{ minWidth: '120px', fontWeight: 'normal' }}
                      >
                        Refresh
                      </Button>
                      </div>
                    )} */}
                  </div>
                )}              </div>
            </div>
          </div>
        </div>
      </div>

      {/* Programming Drawer */}
      <ProgrammingDrawer
        open={isProgrammingOpen}
        onOpenChange={setIsProgrammingOpen}
        selectedProgram={selectedProgramForProgramming}
        serialNumber={selectedDevice?.serialNumber}
        objectInstance={selectedDevice?.objectInstance}
        onWritten={() => { void fetchPrograms(); }}
      />
    </div>
  );
};

export default ProgramsPage;