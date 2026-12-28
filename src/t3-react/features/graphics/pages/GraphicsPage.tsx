/**
 * GraphicsPage Component
 *
 * Display and edit graphical floor plans - Azure Portal style
 */

import React, { useState, useEffect, useCallback, useRef } from 'react';
import { useNavigate } from 'react-router-dom';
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
import { GraphicRefreshApi } from '../services/graphicRefreshApi';
import type { Graphic } from '../../../../lib/t3-database/types/graphics.types';
import { PanelDataRefreshService } from '../../../shared/services/panelDataRefreshService';
import { useStatusBarStore } from '../../../store/statusBarStore';
import styles from './GraphicsPage.module.css';
import { useRegisterCsvHandlers } from '@t3-react/shared/context/CsvOperationsContext';
import { parseCsvFile, mapCsvToObjects } from '@t3-react/shared/utils/csvUtils';
import LogUtil from '@hvac/Util/LogUtil';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import { designerPath } from '@t3-react/features/designer/kinds';
import { resolveHvacDocumentId } from '@t3-react/features/designer/documents/hvac/hvacDocumentId';

/** Cell size limits - the strings the device stores (ud_str.h: STR_SCREEN_DESCRIPTION_LENGTH / STR_SCREEN_LABLE_LENGTH). */
const MAX_FULL_LABEL = 20;
const MAX_LABEL = 8;

/** The two editable fields of a screen: Full Label = description, Label = label. */
type GraphicField = 'description' | 'label';

/** Slot number printed in the row id ("GRP7" -> 7); 0 when there is none. */
const slotOf = (item: Graphic): number => {
  const slot = Number(String(item.graphicId || item.Graphic_ID || '').replace(/\D+/g, ''));
  return Number.isFinite(slot) && slot >= 1 ? slot : 0;
};

export const GraphicsPage: React.FC = () => {
  // [DISABLED] Auto-switch-to-next-device on scroll — commented out for now.
  // const { selectedDevice, treeData, selectDevice, getNextDevice, getFilteredDevices } = useDeviceTreeStore();
  const { selectedDevice, treeData, selectDevice, getFilteredDevices } = useDeviceTreeStore();
  const setMessage = useStatusBarStore((state) => state.setMessage);
  const navigate = useNavigate();

  const [graphics, setGraphics] = useState<Graphic[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [autoRefreshed, setAutoRefreshed] = useState(false);
  const [dbChecked, setDbChecked] = useState(false);
  const deviceRefreshedRef = useRef<number | null>(null);
  // Inline editing (same contract as the Inputs page): the cell shows text, a double-click opens
  // an input with a save button, Enter / the button writes it, Escape restores the old text.
  const [editingCell, setEditingCell] = useState<{ slot: number; field: GraphicField } | null>(null);
  const [editValue, setEditValue] = useState('');
  const [isSaving, setIsSaving] = useState(false);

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
        const firstDevice = filteredDevices[0];
        selectDevice(firstDevice);
      }
    }
  }, [selectedDevice, treeData, selectDevice, getFilteredDevices]);

  // Fetch graphics for selected device
  const fetchGraphics = useCallback(async () => {
    if (!selectedDevice) {
      setGraphics([]);
      return;
    }

    setLoading(true);
    setError(null);

    try {
      const graphics = await GraphicRefreshApi.loadAllFromDB(selectedDevice.serialNumber);
      setGraphics(graphics || []);
    } catch (err) {
      const errorMessage = err instanceof Error ? err.message : 'Failed to load graphics';
      setError(errorMessage);
      LogUtil.Error('Error fetching graphics:', err);
    } finally {
      setLoading(false);
      setDbChecked(true);
    }
  }, [selectedDevice]);

  useEffect(() => {
    fetchGraphics();
  }, [fetchGraphics]);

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

      if (graphics.length > 0) {
        setAutoRefreshed(true);
        return;
      }

      setLoading(true);

      try {
        // Use PanelDataRefreshService with Action 17 (GET_WEBVIEW_LIST)
        // EntryType.GROUP = 10 (BAC_GRP)
        const result = await PanelDataRefreshService.refreshFromDevice({
          serialNumber: selectedDevice.serialNumber,
          type: 'graphic',
          panelId: selectedDevice.panelNumber ?? selectedDevice.panelId,
          objectInstance: selectedDevice.objectInstance,
          onLoadingChange: (loading) => {
            if (loading) {
              setMessage(`Loading graphics from ${selectedDevice.nameShowOnTree} (Action 17)...`, 'info');
            }
          }
        });
        setMessage(`Synced ${result.itemCount} graphics from ${selectedDevice.nameShowOnTree}`, 'success');
      } catch (error) {
        LogUtil.Error('[GraphicsPage] Auto-refresh failed:', error);
        setMessage(`Failed to sync graphics: ${error instanceof Error ? error.message : 'Unknown error'}`, 'error');
      } finally {
        // Always reload from database to show what was actually saved
        await fetchGraphics();
        setLoading(false);
        setAutoRefreshed(true);
      }
    };

    checkAndRefresh();
  }, [dbChecked, loading, selectedDevice, autoRefreshed, fetchGraphics, graphics.length, setMessage]);

  // [DISABLED] Auto-scroll to next device when reaching bottom — commented out for now.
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

    if (isAtBottom && graphics.length > 0) {
      isAtBottomRef.current = true;
    } else {
      isAtBottomRef.current = false;
    }
  }, [isLoadingNextDevice, loading, graphics.length]);

  const handleWheel = useCallback((e: React.WheelEvent<HTMLDivElement>) => {
    if (isLoadingNextDevice || loading || graphics.length === 0) return;

    if (e.deltaY > 0 && isAtBottomRef.current) {
      isAtBottomRef.current = false;
      loadNextDevice();
    }
  }, [isLoadingNextDevice, loading, graphics.length, loadNextDevice]);
  */

  // Refresh all graphics from device using Action 17
  const handleRefreshFromDevice = async () => {
    if (!selectedDevice) return;

    setRefreshing(true);
    try {

      // Use PanelDataRefreshService with Action 17 (GET_WEBVIEW_LIST)
      // EntryType.GROUP = 10 (BAC_GRP)
      const result = await PanelDataRefreshService.refreshFromDevice({
        serialNumber: selectedDevice.serialNumber,
        type: 'graphic',
        panelId: selectedDevice.panelNumber ?? selectedDevice.panelId,
        objectInstance: selectedDevice.objectInstance,
        onLoadingChange: (loading) => {
          if (loading) {
            setMessage(`Loading graphics from ${selectedDevice.nameShowOnTree} (Action 17)...`, 'info');
          }
        }
      });

      setMessage(`Synced ${result.itemCount} graphics from ${selectedDevice.nameShowOnTree}`, 'success');

      // Reload from database to show saved data
      await fetchGraphics();
    } catch (error) {
      LogUtil.Error('[GraphicsPage] Refresh failed:', error);
      const errorMsg = error instanceof Error ? error.message : 'Failed to refresh graphics';
      setError(errorMsg);
      setMessage(`Failed to sync graphics: ${errorMsg}`, 'error');
    } finally {
      setRefreshing(false);
    }
  };

  usePageRefresh(handleRefreshFromDevice);

  // Auto-scroll to top after device change
  useEffect(() => {
    if (selectedDevice && scrollContainerRef.current) {
      scrollContainerRef.current.scrollTo({
        top: 0,
        behavior: 'auto'
      });
    }
  }, [selectedDevice]);

  const handleExport = () => {
    if (graphics.length === 0) return;

    const csvContent = [
      ['Graphic ID', 'Label', 'Full Label', 'Picture File', 'Switch Node', 'Element Count'].join(','),
      ...graphics.map(g => [
        g.graphicId || '',
        g.graphicLabel || '',
        g.graphicFullLabel || '',
        g.graphicPictureFile || '',
        g.switchNode || '',
        g.graphicTotalPoint || '',
      ].join(',')),
    ].join('\n');

    const blob = new Blob([csvContent], { type: 'text/csv' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `graphics_${selectedDevice?.serialNumber || 'export'}.csv`;
    a.click();
    URL.revokeObjectURL(url);
  };

  // Register CSV export handler with global context (Tools menu)
  const handleImport = async (file: File) => {
    const { headers, rows } = await parseCsvFile(file);
    if (rows.length === 0) return;
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<Graphic>[] = [
      { header: 'Graphic ID', accessor: g => g.graphicId, setter: (g, v) => { g.graphicId = v; } },
      { header: 'Label', accessor: g => g.graphicLabel, setter: (g, v) => { g.graphicLabel = v; } },
      { header: 'Full Label', accessor: g => g.graphicFullLabel, setter: (g, v) => { g.graphicFullLabel = v; } },
      { header: 'Picture File', accessor: g => g.graphicPictureFile, setter: (g, v) => { g.graphicPictureFile = v; } },
      { header: 'Switch Node', accessor: g => g.switchNode, setter: (g, v) => { g.switchNode = v; } },
      { header: 'Element Count', accessor: g => g.graphicTotalPoint, setter: (g, v) => { g.graphicTotalPoint = v; } },
    ];
    const imported = mapCsvToObjects(headers, rows, csvColumns, () => ({} as Graphic));
    setGraphics(imported);
  };

  useRegisterCsvHandlers(handleExport, handleImport);

  /**
   * Designer route for one graphic row — every row has one.
   *
   * The HVAC drawing is addressed by the device + graphic slot: the designer resolves the pair into the
   * record id `device-<serial>-graphic-<n>` (hvacDocumentId.ts), the same URL the Design Hub's
   * create-and-open uses. If a drawing already exists for that slot the designer loads it; if not, it
   * opens an empty drawing bound to the same identity, ready to draw and save.
   */
  const drawingUrl = useCallback((graphic: Graphic): string | null => {
    const graphicId = graphic.graphicId || graphic.Graphic_ID;
    if (!selectedDevice || !graphicId) return null;

    const slot = Number(String(graphicId).replace(/\D+/g, ''));
    if (!Number.isFinite(slot) || slot < 1) return null;

    const query = new URLSearchParams({
      device: String(selectedDevice.serialNumber),
      graphic: String(slot),
    });
    const name = (graphic.graphicLabel || graphic.graphicFullLabel || '').trim() || `Graphic ${slot}`;
    query.set('name', name);

    const documentId = resolveHvacDocumentId(undefined, query);
    return `${designerPath('hvac-schematic', documentId)}?${query.toString()}`;
  }, [selectedDevice]);

  const panelIdOf = useCallback((device: typeof selectedDevice): number => {
    if (!device) return 0;
    return device.panelNumber ?? device.panelId ?? 0;
  }, []);

  /**
   * Write one editable cell of a graphic to the device (Action 16, BAC_GRP).
   *
   * Same rules as the desktop screen grid (BacnetScreen.cpp, SCREEN_DESCRIPTION / SCREEN_LABEL):
   * Full Label ≤ 20 characters, Label ≤ 8 and stored uppercase, and neither may repeat another row.
   */
  const commitGraphicText = useCallback(
    async (item: Graphic, field: GraphicField, text: string) => {
      if (!selectedDevice) return;

      const slot = slotOf(item);
      if (slot === 0) return;

      const trimmed = field === 'label' ? text.trim().toUpperCase() : text.trim();
      const max = field === 'label' ? MAX_LABEL : MAX_FULL_LABEL;
      const title = field === 'label' ? 'Label' : 'Full Label';
      if (trimmed.length > max) {
        setError(`${title} can not be longer than ${max} characters.`);
        return;
      }

      const current = field === 'label' ? item.graphicLabel || '' : item.graphicFullLabel || '';
      if (trimmed === current.trim()) return;

      const duplicate = graphics.some(other => {
        if (other === item) return false;
        const value = field === 'label' ? other.graphicLabel || '' : other.graphicFullLabel || '';
        return trimmed !== '' && value.trim().toUpperCase() === trimmed.toUpperCase();
      });
      if (duplicate) {
        setError(`${title} "${trimmed}" is already used by another graphic.`);
        return;
      }

      setError(null);
      try {
        await GraphicRefreshApi.updateGraphic(selectedDevice.serialNumber, panelIdOf(selectedDevice), slot - 1, {
          [field]: trimmed,
        });
        setGraphics(prev =>
          prev.map(row =>
            row === item
              ? { ...row, [field === 'label' ? 'graphicLabel' : 'graphicFullLabel']: trimmed }
              : row
          )
        );
      } catch (err) {
        setError(err instanceof Error ? err.message : 'The write failed.');
      }
    },
    [selectedDevice, graphics, panelIdOf]
  );

  /** Open the editor of one cell with its current text. */
  const handleCellDoubleClick = (item: Graphic, field: GraphicField) => {
    const slot = slotOf(item);
    if (slot === 0) return;
    setEditingCell({ slot, field });
    setEditValue((field === 'label' ? item.graphicLabel : item.graphicFullLabel) || '');
  };

  const handleEditCancel = () => {
    setEditingCell(null);
    setEditValue('');
  };

  /** Save the open cell (Enter, the save button, or leaving the field) and close it. */
  const handleEditSave = async () => {
    if (!editingCell) {
      setEditingCell(null);
      return;
    }

    const { slot, field } = editingCell;
    const item = graphics.find(row => slotOf(row) === slot);
    if (!item) {
      handleEditCancel();
      return;
    }

    setIsSaving(true);
    try {
      await commitGraphicText(item, field, editValue);
    } finally {
      setIsSaving(false);
      setEditingCell(null);
      setEditValue('');
    }
  };

  const handleEditKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      void handleEditSave();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      handleEditCancel();
    }
  };

  const [searchQuery, setSearchQuery] = useState('');
  const [sortState, setSortState] = useState<{ sortColumn: string; sortDirection: 'ascending' | 'descending' } | undefined>();
  const [sortKey, setSortKey] = useState(0);
  const prevSortRef = React.useRef<{ sortColumn: string; sortDirection: string } | undefined>();

  const handleSearchChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    setSearchQuery(e.target.value);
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

  // Filter and sort graphics
  const filteredGraphics = graphics.filter(g =>
    searchQuery === '' ||
    (g.graphicLabel?.toLowerCase().includes(searchQuery.toLowerCase())) ||
    (g.graphicFullLabel?.toLowerCase().includes(searchQuery.toLowerCase())) ||
    (g.graphicId?.toLowerCase().includes(searchQuery.toLowerCase())) ||
    (g.graphicPictureFile?.toLowerCase().includes(searchQuery.toLowerCase()))
  );

  // Display data with search filtering (sorting handled by DataGrid built-in)
  const displayGraphics = React.useMemo(() => {
    if (filteredGraphics.length === 0 && graphics.length === 0) {
      // The device holds BAC_SCREEN_COUNT (16) screens, same as the desktop grid.
      return Array(16).fill(null).map((_, index) => ({
        GraphicId: -(index + 1),
        serialNumber: selectedDevice?.serialNumber || 0,
        graphicId: '', switchNode: '', graphicLabel: '', graphicFullLabel: '',
        graphicPictureFile: '', graphicTotalPoint: '0',
      }));
    }
    return filteredGraphics;
  }, [filteredGraphics, selectedDevice, graphics.length]);

  // Helper to identify empty rows
  const isEmptyRow = (item: Graphic) => !item.graphicId && graphics.length === 0;

  // Define columns matching C++ BacnetScreen columns
  const columns: TableColumnDefinition<Graphic>[] = [
    // 1. Graphic # (desktop: SCREEN_NUM, "Graphic")
    createTableColumn<Graphic>({
      columnId: 'Graphic_ID',
      renderHeaderCell: () => (
        <span>Graphic</span>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (item.graphicId || '')}
        </TableCellLayout>
      ),
    }),
    // 2. Full Label — editable (desktop SCREEN_DESCRIPTION, EditBox)
    createTableColumn<Graphic>({
      columnId: 'Full_Label',
      renderHeaderCell: () => (
        <span>Full Label</span>
      ),
      renderCell: (item) => {
        if (isEmptyRow(item)) {
          return <TableCellLayout></TableCellLayout>;
        }
        const slot = slotOf(item);
        const isEditing = editingCell?.slot === slot && editingCell?.field === 'description';

        return (
          <TableCellLayout>
            {isEditing ? (
              <div className={styles.editInputContainer}>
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
                onDoubleClick={() => handleCellDoubleClick(item, 'description')}
                title="Double-click to edit"
              >
                <Text size={200} weight="regular">{item.graphicFullLabel || ''}</Text>
              </div>
            )}
          </TableCellLayout>
        );
      },
    }),
    // 3. Label — editable (desktop SCREEN_LABEL, EditBox, uppercase)
    createTableColumn<Graphic>({
      columnId: 'Label',
      renderHeaderCell: () => (
        <span>Label</span>
      ),
      renderCell: (item) => {
        if (isEmptyRow(item)) {
          return <TableCellLayout></TableCellLayout>;
        }
        const slot = slotOf(item);
        const isEditing = editingCell?.slot === slot && editingCell?.field === 'label';

        return (
          <TableCellLayout>
            {isEditing ? (
              <div className={styles.editInputContainer}>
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
                onDoubleClick={() => handleCellDoubleClick(item, 'label')}
                title="Double-click to edit"
              >
                <Text size={200} weight="regular">{item.graphicLabel || ''}</Text>
              </div>
            )}
          </TableCellLayout>
        );
      },
    }),
    // 4. Picture File
    createTableColumn<Graphic>({
      columnId: 'Picture_File',
      renderHeaderCell: () => (
        <span>Picture File</span>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (item.graphicPictureFile || '')}
        </TableCellLayout>
      ),
    }),
    createTableColumn<Graphic>({
      columnId: 'Element_Count',
      renderHeaderCell: () => (
        <span>Element Count</span>
      ),
      renderCell: (item) => (
        <TableCellLayout>
          {!isEmptyRow(item) && (item.graphicTotalPoint || '0')}
        </TableCellLayout>
      ),
    }),
    // Actions column - open this drawing in the HVAC designer (a link, every row enabled)
    createTableColumn<Graphic>({
      columnId: 'actions',
      renderHeaderCell: () => <span className={styles.headerCellCenter}>Action</span>,
      renderCell: (item) => {
        if (isEmptyRow(item)) {
          return <TableCellLayout></TableCellLayout>;
        }

        const target = drawingUrl(item);
        if (!target) {
          return <TableCellLayout></TableCellLayout>;
        }

        return (
          <TableCellLayout>
            <Link
              href={`#${target}`}
              title="Open this drawing in the HVAC designer"
              onClick={(event) => {
                // Let the browser handle open-in-new-tab / copy-link; otherwise stay in the app.
                if (event.ctrlKey || event.metaKey || event.shiftKey || event.button !== 0) return;
                event.preventDefault();
                event.stopPropagation();
                navigate(target);
              }}
            >
              Open Drawing
            </Link>
          </TableCellLayout>
        );
      },
    }),
  ];

  return (
    <div className={styles.container}>
      <div className={styles.bladeContentContainer}>
        <div className={styles.bladeContentWrapper}>
          <div className={styles.bladeContent}>
            <div className={styles.partContent}>

              {error && (
                <div className={styles.errorNotice}>
                  <ErrorCircleRegular className={styles.iconError} />
                  <Text className={styles.textError}>
                    {error}
                  </Text>
                </div>
              )}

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
                      placeholder="Search graphics..."
                      value={searchQuery}
                      onChange={handleSearchChange}
                      spellCheck="false"
                      role="searchbox"
                      aria-label="Search graphics"
                    />
                  </div>

                  <button
                    className={styles.toolbarButton}
                    onClick={handleRefreshFromDevice}
                    disabled={refreshing}
                    title="Refresh all graphics from device"
                  >
                    <ArrowClockwiseRegular />
                    <span>{refreshing ? 'Refreshing...' : 'Refresh'}</span>
                  </button>

                  <div className={styles.toolbarSeparator} role="separator" />

                  {/* Info Button with Tooltip */}
                  <Tooltip
                    content={`Showing graphics for ${selectedDevice.nameShowOnTree} (SN: ${selectedDevice.serialNumber}). This table displays all configured graphic floor plans and their associated elements.`}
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
                {loading && graphics.length === 0 && (
                  <div className={styles.loadingBar}>
                    <Spinner size="tiny" />
                    <Text size={200} weight="regular">Loading graphics...</Text>
                  </div>
                )}

                {/* No Device Selected */}
                {!selectedDevice && !loading && (
                  <div className={styles.noData}>
                    <div className={styles.centerText}>
                      <Text size={400} weight="semibold">No device selected</Text>
                      <br />
                      <Text size={200}>Please select a device from the tree to view graphics</Text>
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
                      items={displayGraphics}
                      columns={columns}
                      sortable
                      sortState={sortState}
                      onSortChange={handleSortChange}
                      resizableColumns
                      resizableColumnsOptions={{ autoFitColumns: false }}
                      style={{ width: '100%', border: '1px solid #d1d1d1', borderRadius: 0, backgroundColor: '#fff' }}
                      getRowId={(item) => {
                        const id = item.GraphicId ?? item.graphicId ?? `empty-${displayGraphics.indexOf(item)}`;
                        return `${item.serialNumber ?? 'unknown'}-${id}`;
                      }}
                    >
                      <DataGridHeader>
                        <DataGridRow>
                          {({ renderHeaderCell }) => (
                            <DataGridHeaderCell>{renderHeaderCell()}</DataGridHeaderCell>
                          )}
                        </DataGridRow>
                      </DataGridHeader>
                      <DataGridBody<Graphic>>
                        {({ item, rowId }) => (
                          <DataGridRow<Graphic> key={rowId}>
                            {({ renderCell }) => (
                              <DataGridCell>{renderCell(item)}</DataGridCell>
                            )}
                          </DataGridRow>
                        )}
                      </DataGridBody>
                    </DataGrid>
                  </div>
                )}

                {/* [DISABLED] Auto-load indicator — commented out for now.
                {isLoadingNextDevice && (
                  <div className={styles.autoLoadIndicator}>
                    <Spinner size="tiny" />
                    <Text size={200}>Loading next device...</Text>
                  </div>
                )}
                */}

              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};