/**
 * Buildings Page - read only.
 *
 * The buildings of a T3000 installation live in the master database (T3000.db) and in the
 * Database\Buildings\<name> folders, both owned by the desktop app: a building is added,
 * changed or deleted in the desktop "Building Configration" page (Alt+B), never from the web.
 * This page therefore only lists the same rows the desktop page lists - same columns, same
 * order - and its info bar points the user at T3000 for every change.
 */

import React, { useCallback, useMemo, useState } from 'react';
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
} from '@fluentui/react-components';
import {
  ArrowClockwiseRegular,
  SearchRegular,
  ErrorCircleRegular,
  InfoRegular,
} from '@fluentui/react-icons';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import {
  BuildingConfigRow,
  readBuildings,
} from '../services/buildingConfigService';
import styles from './BuildingsPage.module.css';

/** Empty cells read "-", as the desktop list shows them. */
const show = (value: string): string => (value.trim() === '' ? '-' : value);

/** The columns of the desktop Building Configration list, in its order. */
const columns: TableColumnDefinition<BuildingConfigRow>[] = [
  createTableColumn<BuildingConfigRow>({
    columnId: 'item',
    compare: (a, b) => a.item - b.item,
    renderHeaderCell: () => 'Item',
    renderCell: (row) => (
      <TableCellLayout>
        {row.isDefault ? <span className={styles.defaultBadge}>Selected</span> : row.item}
      </TableCellLayout>
    ),
  }),
  createTableColumn<BuildingConfigRow>({
    columnId: 'name',
    compare: (a, b) => a.name.localeCompare(b.name),
    renderHeaderCell: () => 'Building',
    renderCell: (row) => <TableCellLayout>{show(row.name)}</TableCellLayout>,
  }),
  createTableColumn<BuildingConfigRow>({
    columnId: 'protocol',
    compare: (a, b) => a.protocol.localeCompare(b.protocol),
    renderHeaderCell: () => 'Protocol',
    renderCell: (row) => <TableCellLayout>{show(row.protocol)}</TableCellLayout>,
  }),
  createTableColumn<BuildingConfigRow>({
    columnId: 'ipAddress',
    compare: (a, b) => a.ipAddress.localeCompare(b.ipAddress),
    renderHeaderCell: () => 'IP/Domain/Tel#/SerialNumber',
    renderCell: (row) => <TableCellLayout>{show(row.ipAddress)}</TableCellLayout>,
  }),
  createTableColumn<BuildingConfigRow>({
    columnId: 'ipPort',
    compare: (a, b) => a.ipPort.localeCompare(b.ipPort),
    renderHeaderCell: () => 'Modbus TCP Port',
    renderCell: (row) => <TableCellLayout>{show(row.ipPort)}</TableCellLayout>,
  }),
  createTableColumn<BuildingConfigRow>({
    columnId: 'comPort',
    compare: (a, b) => a.comPort.localeCompare(b.comPort),
    renderHeaderCell: () => 'COM Port',
    renderCell: (row) => <TableCellLayout>{show(row.comPort)}</TableCellLayout>,
  }),
  createTableColumn<BuildingConfigRow>({
    columnId: 'baudRate',
    compare: (a, b) => a.baudRate.localeCompare(b.baudRate),
    renderHeaderCell: () => 'Baud Rate',
    renderCell: (row) => <TableCellLayout>{show(row.baudRate)}</TableCellLayout>,
  }),
  createTableColumn<BuildingConfigRow>({
    columnId: 'buildingPath',
    compare: (a, b) => a.buildingPath.localeCompare(b.buildingPath),
    renderHeaderCell: () => 'Building Path',
    renderCell: (row) => <TableCellLayout>{show(row.buildingPath)}</TableCellLayout>,
  }),
];

export const BuildingsPage: React.FC = () => {
  const [buildings, setBuildings] = useState<BuildingConfigRow[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');

  const loadBuildings = useCallback(async () => {
    setRefreshing(true);
    setError(null);
    try {
      setBuildings(await readBuildings());
    } catch (err) {
      setError(err instanceof Error ? err.message : 'The buildings could not be read from T3000');
    } finally {
      setRefreshing(false);
      setLoading(false);
    }
  }, []);

  React.useEffect(() => {
    loadBuildings();
  }, [loadBuildings]);

  usePageRefresh(loadBuildings);

  const visibleBuildings = useMemo(() => {
    const query = searchQuery.trim().toLowerCase();
    if (query === '') {
      return buildings;
    }
    return buildings.filter((row) =>
      [row.name, row.protocol, row.ipAddress, row.ipPort, row.comPort, row.baudRate, row.buildingPath]
        .some((value) => value.toLowerCase().includes(query))
    );
  }, [buildings, searchQuery]);

  return (
    <div className={styles.container}>
      <div className={styles.bladeContentContainer}>
        <div className={styles.bladeContentWrapper}>
          <div className={styles.bladeContent}>
            <div className={styles.partContent}>

              {error && (
                <div className={styles.errorBanner}>
                  <ErrorCircleRegular className={styles.errorBannerIcon} />
                  <Text className={styles.errorBannerText}>{error}</Text>
                </div>
              )}

              {/* Buildings belong to T3000: the page reads them, the desktop changes them. */}
              <div className={styles.infoBanner}>
                <InfoRegular className={styles.infoBannerIcon} />
                <Text className={styles.infoBannerText}>
                  Read only. To add, update or delete a building, use the T3000 desktop app &ndash;
                  Building Configration (Alt+B).
                </Text>
              </div>

              <div className={styles.toolbar}>
                <div className={styles.toolbarContainer}>
                  <div className={styles.searchInputWrapper}>
                    <SearchRegular className={styles.searchIcon} />
                    <input
                      className={styles.searchInput}
                      type="text"
                      placeholder="Search buildings..."
                      value={searchQuery}
                      onChange={(e: React.ChangeEvent<HTMLInputElement>) => setSearchQuery(e.target.value)}
                      spellCheck="false"
                      role="searchbox"
                      aria-label="Search buildings"
                    />
                  </div>

                  <button
                    className={styles.toolbarButton}
                    onClick={loadBuildings}
                    disabled={refreshing}
                    aria-label="Refresh"
                  >
                    <ArrowClockwiseRegular className={refreshing ? styles.rotating : ''} />
                    <span>{refreshing ? 'Refreshing...' : 'Refresh'}</span>
                  </button>
                </div>
              </div>

              <div className={styles.noPaddingWrapper}>
                <hr className={styles.overviewHr} />
              </div>

              <div className={styles.dockingBody}>
                {loading && (
                  <div className={styles.loadingRow}>
                    <Spinner size="tiny" />
                    <Text size={200} weight="regular">Loading buildings...</Text>
                  </div>
                )}

                {!loading && visibleBuildings.length === 0 && (
                  <div className={styles.noData}>
                    <div className={styles.centerText}>
                      <Text size={400} weight="semibold">
                        {buildings.length === 0 ? 'No buildings' : 'No matching buildings'}
                      </Text>
                      <br />
                      <Text size={200}>
                        {buildings.length === 0
                          ? 'T3000 has no building in its Building table yet. Add one in the desktop app.'
                          : 'No building matches the search.'}
                      </Text>
                    </div>
                  </div>
                )}

                {!loading && visibleBuildings.length > 0 && (
                  <DataGrid items={visibleBuildings} columns={columns} sortable>
                    <DataGridHeader>
                      <DataGridRow>
                        {({ renderHeaderCell }) => (
                          <DataGridHeaderCell>{renderHeaderCell()}</DataGridHeaderCell>
                        )}
                      </DataGridRow>
                    </DataGridHeader>
                    <DataGridBody<BuildingConfigRow>>
                      {({ item, rowId }) => (
                        <DataGridRow<BuildingConfigRow> key={rowId}>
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
