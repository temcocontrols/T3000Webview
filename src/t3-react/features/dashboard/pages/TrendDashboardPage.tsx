/**
 * Trend Dashboard page — the trend-log sub-home.
 *
 * Combines the blocks that all relate to trend logging and storage:
 *   - Mode banner (Standalone / Shared DB Server / Client)
 *   - Trend & storage overview KPIs (Shared DB / Background Sync, Last Sync,
 *     Records Today, DB Size)
 *   - Trend Logs — Last 24 Hours chart
 *   - Local Database Health / Sync & Database Health
 *   - Monitoring (recent per-device sync activity)
 *   - Network topology (server/client modes)
 */
import React, { useCallback, useEffect, useState } from 'react';
import { Button, Spinner, Tooltip } from '@fluentui/react-components';
import {
  ArrowClockwiseRegular,
  ArrowLeftRegular,
  CheckmarkCircleRegular,
  ChevronRightRegular,
  DataBarVerticalRegular,
  DatabaseRegular,
  DismissCircleRegular,
  InfoRegular,
} from '@fluentui/react-icons';
import { getSyncHealth, getServerSyncMetrics, SyncHealthData, ServerSyncMetrics } from '../services/syncHealthApi';
import { getIniConfig, IniConfig } from '../../database/services/databaseConfigApi';
import { SyncHealthWidget } from '../components/SyncHealthWidget';
import { SyncLogDrawer } from '../components/SyncLogDrawer';
import { TrendLogs, TrendDeviceOption } from '../components/TrendLogs';
import { TrendlogVerifyDrawer } from '../../trendlogs/components/TrendlogVerifyDrawer';
import { RecentActivity, ActivitySummary } from '../components/RecentActivity';
import { NetworkTopologyWidget } from '../components/NetworkTopologyWidget';
import { ModeBanner } from '../components/ModeBanner';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import { useNavigate } from 'react-router-dom';
import styles from './TrendDashboardPage.module.css';

export const TrendDashboardPage: React.FC = () => {
  const navigate = useNavigate();
  const [currentTime, setCurrentTime] = useState(new Date());
  const [syncHealth, setSyncHealth] = useState<SyncHealthData | null>(null);
  const [healthLoading, setHealthLoading] = useState(true);
  const [healthError, setHealthError] = useState<string | null>(null);
  const [syncLogOpen, setSyncLogOpen] = useState(false);
  const [activitySummary, setActivitySummary] = useState<ActivitySummary | null>(null);
  const [activityRefreshKey, setActivityRefreshKey] = useState(0);
  const [trendRefreshKey, setTrendRefreshKey] = useState(0);
  const [verifyDrawerOpen, setVerifyDrawerOpen] = useState(false);
  const [verifySerial, setVerifySerial] = useState<number | null>(null);
  const [verifyPanel, setVerifyPanel] = useState<number | null>(null);
  const [verifyDevices, setVerifyDevices] = useState<TrendDeviceOption[]>([]);
  const [iniConfig, setIniConfig] = useState<IniConfig | null>(null);
  const [serverMetrics, setServerMetrics] = useState<ServerSyncMetrics | null>(null);
  const [fastPolling, setFastPolling] = useState(false);

  const appMode: 'standalone' | 'server' | 'client' = syncHealth
    ? (syncHealth.role === 'server' ? 'server' : syncHealth.role === 'client' ? 'client' : 'standalone')
    : (iniConfig?.enabled ? (iniConfig.role === 'server' ? 'server' : 'client') : 'standalone');

  const iniMode: 'standalone' | 'server' | 'client' = iniConfig?.enabled
    ? (iniConfig.role === 'server' ? 'server' : 'client')
    : 'standalone';
  const restartPending = !!syncHealth && iniConfig !== null && iniMode !== appMode;

  useEffect(() => {
    setFastPolling(restartPending);
  }, [restartPending]);

  const fetchIniConfig = useCallback(async () => {
    try { setIniConfig(await getIniConfig()); } catch { /* ignore */ }
  }, []);

  useEffect(() => { fetchIniConfig(); }, [fetchIniConfig]);

  // Live clock (network topology header)
  useEffect(() => {
    const id = setInterval(() => setCurrentTime(new Date()), 1000);
    return () => clearInterval(id);
  }, []);

  const fetchHealth = useCallback(async () => {
    try {
      const health = await getSyncHealth();
      setSyncHealth(health);
      setHealthError(null);
      if (health.role === 'client') {
        getServerSyncMetrics().then(setServerMetrics).catch(() => setServerMetrics(null));
      } else {
        setServerMetrics(null);
      }
    } catch (e) {
      setHealthError(e instanceof Error ? e.message : 'Failed to load sync health');
    } finally {
      setHealthLoading(false);
    }
  }, []);

  useEffect(() => {
    fetchHealth();
    const interval = fastPolling ? 3_000 : 60_000;
    const id = setInterval(fetchHealth, interval);
    return () => clearInterval(id);
  }, [fetchHealth, fastPolling]);

  usePageRefresh(fetchHealth);

  const centerDbOk: boolean | null = syncHealth
    ? (syncHealth.centerDbEnabled ? syncHealth.centerDbConnected : null)
    : null;

  const centerDbDetail: string = syncHealth
    ? syncHealth.centerDbEnabled
      ? (() => {
          const backend = (syncHealth.centerDbEnabled && syncHealth.backendType === 'sqlite')
            ? 'SQL Server'
            : syncHealth.backendType === 'mssql' ? 'SQL Server'
            : syncHealth.backendType;
          const role = syncHealth.role === 'server' ? 'Server'
            : syncHealth.role === 'client' ? 'Client'
            : syncHealth.role;
          return `${backend} · ${role}`;
        })()
      : 'Standalone mode'
    : '—';

  return (
    <div className={styles.container}>
      <div className={styles.scrollArea}>

        {/* ── Page header ── */}
        <div className={styles.pageHeader}>
          <Button
            size="small"
            appearance="subtle"
            icon={<ArrowLeftRegular />}
            onClick={() => navigate('/t3000/trendlogs?tab=default')}
            title="Back to Trend Logs"
            aria-label="Back to Trend Logs"
          />
          <div className={styles.pageTitleWrap}>
            <h2 className={styles.pageTitle}>Trend Dashboard</h2>
            <span className={styles.pageSubtitle}>Trend logs, database storage, sync & activity</span>
          </div>
          <div className={styles.pageActions}>
            <Button
              size="small"
              appearance="subtle"
              icon={<ArrowClockwiseRegular />}
              onClick={fetchHealth}
              title="Refresh"
            />
            <Button
              size="small"
              appearance="outline"
              icon={<DatabaseRegular />}
              onClick={() => { window.location.hash = '#/t3000/database/config?from=trend-dashboard'; }}
            >
              DB Config
            </Button>
          </div>
        </div>

        {/* ── Mode Banner (Standalone / Shared DB Server / Client) ── */}
        <ModeBanner
          appMode={appMode}
          syncHealth={syncHealth}
          iniConfig={iniConfig}
          configFrom="trend-dashboard"
          onModeChanged={() => { fetchIniConfig(); fetchHealth(); setFastPolling(true); }}
        />

        {/* ── Trend & storage overview KPIs ── */}
        <div className={styles.section}>
          <div className={styles.sectionHeader}>
            <h3 className={styles.sectionTitle}>Trend &amp; Storage Overview</h3>
            <div className={styles.sectionHeaderActions}>
              <Button
                size="small"
                appearance="subtle"
                icon={<ArrowClockwiseRegular />}
                onClick={fetchHealth}
                title="Refresh"
              />
            </div>
          </div>
          {healthLoading ? (
            <div className={styles.loadingBar}>
              <Spinner size="tiny" />
              <span>Loading…</span>
            </div>
          ) : (
            <div className={styles.kpiRow}>

              {/* Shared DB (server/client) OR Background Sync (standalone) */}
              {appMode === 'standalone' ? (
                <div className={styles.kpiCard}>
                  <span className={styles.kpiLabel}>Background Sync</span>
                  <span className={styles.kpiValueMd}>N/A</span>
                  <span className={styles.kpiDetail}>Disabled in standalone mode</span>
                </div>
              ) : (
                <div className={styles.kpiCard}>
                  <span className={styles.kpiLabel}>Shared DB</span>
                  <span className={`${styles.kpiValueMd} ${
                    centerDbOk === true ? styles.kpiValueGreen : centerDbOk === false ? styles.kpiValueRed : ''
                  }`}>
                    {centerDbOk === true ? 'Connected' : centerDbOk === false ? 'Disconnected' : '—'}
                  </span>
                  <span className={styles.kpiDetail}>{centerDbDetail}</span>
                </div>
              )}

              {/* Last Poll (standalone) / Last Sync (server/client) */}
              {(() => {
                const syncAgo = appMode === 'client' && serverMetrics?.ok
                  ? (serverMetrics.lastSyncAgo ?? '—')
                  : (syncHealth?.lastSyncAgo ?? '—');
                const syncTime = appMode === 'client' && serverMetrics?.ok
                  ? (serverMetrics.lastSyncTime ?? 'No data')
                  : (syncHealth?.lastSyncTime ?? 'No data recorded');
                const devCount = appMode === 'client' && serverMetrics?.ok
                  ? serverMetrics.devicesSyncedToday
                  : (syncHealth?.devicesSyncedToday ?? 0);
                return (
                  <div className={styles.kpiCard}>
                    <span className={styles.kpiLabel}>{appMode === 'standalone' ? 'Last Poll' : 'Last Sync'}</span>
                    <Tooltip content={appMode === 'standalone' ? 'No background sync in standalone mode' : syncTime} relationship="description">
                      <span className={styles.kpiValueMd}>{appMode === 'standalone' ? '—' : syncAgo}</span>
                    </Tooltip>
                    <span className={styles.kpiDetail}>
                      {appMode === 'standalone'
                        ? 'No sync in standalone mode'
                        : `${devCount} device${devCount !== 1 ? 's' : ''} today`}
                    </span>
                  </div>
                );
              })()}

              {/* Records Today */}
              {(() => {
                const rec = appMode === 'client' && serverMetrics?.ok
                  ? serverMetrics.recordsToday
                  : syncHealth?.recordsToday;
                return (
                  <div className={styles.kpiCard}>
                    <span className={styles.kpiLabel}>Records Today</span>
                    <span className={styles.kpiValue}>
                      {appMode === 'standalone' ? '—' : (rec?.total.toLocaleString() ?? '—')}
                    </span>
                    <span className={styles.kpiDetail}>
                      {appMode === 'standalone'
                        ? 'N/A in standalone mode'
                        : (rec
                          ? `${rec.inputs}in · ${rec.outputs}out · ${rec.variables}var`
                          : '—')}
                    </span>
                  </div>
                );
              })()}

              {/* DB Size */}
              <div className={styles.kpiCard}>
                <span className={styles.kpiLabel}>DB Size</span>
                <span className={styles.kpiValueMd}>{syncHealth?.dbSizeHuman ?? '—'}</span>
                <Tooltip content={syncHealth?.dbFolderPath ?? '—'} relationship="description">
                  <span className={styles.kpiDetailMono}>{syncHealth?.dbFolderPath ?? '—'}</span>
                </Tooltip>
              </div>

            </div>
          )}
        </div>

        {/* ── Trend Logs ── */}
        <div className={styles.section}>
          <div className={styles.sectionHeader}>
            <div className={styles.sectionTitleRow}>
              <h3 className={`${styles.sectionTitle} ${styles.sectionTitleStatic}`}>Trend Logs — Last 24 Hours</h3>
              <Tooltip
                relationship="description"
                content="Shows the last 24h trend history. Use View All for detailed point-level diagnostics and filtering."
              >
                <button className={styles.sectionInfoButton} aria-label="About Trend Logs section">
                  <InfoRegular style={{ fontSize: '12px' }} />
                </button>
              </Tooltip>
              <button
                className={styles.viewAll}
                onClick={() => { window.location.hash = '#/t3000/haystack-tags'; }}
              >
                Trend Policy <ChevronRightRegular style={{ fontSize: '12px' }} />
              </button>
            </div>
            <div className={styles.sectionHeaderActions}>
              <Button
                size="small"
                appearance="subtle"
                icon={<ArrowClockwiseRegular />}
                onClick={() => setTrendRefreshKey((v) => v + 1)}
                title="Refresh trend logs"
              />
              <Button
                size="small"
                appearance="subtle"
                icon={<DatabaseRegular />}
                onClick={() => { window.location.hash = '#/t3000/trends/chart?mode=full&config=1'; }}
                title="Storage stats — open the Trend Log dialog"
              >
                Storage
              </Button>
              <Button
                size="small"
                appearance="subtle"
                icon={<DataBarVerticalRegular />}
                onClick={() => setVerifyDrawerOpen(true)}
                disabled={verifySerial === null}
                title={verifySerial !== null ? 'Verify trendlog data' : 'Loading device data…'}
              >
                Verify Data
              </Button>
              <button
                className={styles.viewAll}
                onClick={() => { window.location.hash = '#/t3000/trendlogs'; }}
              >
                View All <ChevronRightRegular style={{ fontSize: '12px' }} />
              </button>
            </div>
          </div>
          <div className={styles.trendlogWrapper}>
            <TrendLogs
              key={trendRefreshKey}
              isStandalone={appMode === 'standalone'}
              onVerify={(serial, panel, devs) => { setVerifySerial(serial); setVerifyPanel(panel); setVerifyDevices(devs); }}
            />
          </div>
        </div>

        {verifySerial !== null && (
          <TrendlogVerifyDrawer
            isOpen={verifyDrawerOpen}
            onClose={() => setVerifyDrawerOpen(false)}
            serialNumber={verifySerial}
            panelId={verifyPanel ?? 1}
            devices={verifyDevices}
          />
        )}

        {/* ── Sync & DB Health ── */}
        <div className={styles.section}>
          <div className={styles.sectionHeader}>
            <h3 className={styles.sectionTitle}>
              {appMode === 'standalone' ? 'Local Database Health' : 'Sync \u0026 Database Health'}
            </h3>
          </div>
          <div className={styles.syncHealthWrapper}>
            <SyncHealthWidget
              onViewLog={() => setSyncLogOpen(true)}
              data={syncHealth}
              loading={healthLoading}
              error={healthError}
              onRefresh={fetchHealth}
              isStandalone={appMode === 'standalone'}
              isClient={appMode === 'client'}
              serverMetrics={serverMetrics ?? undefined}
            />
          </div>
        </div>

        {/* ── Monitoring ── */}
        <div className={styles.section}>
          <div className={styles.sectionHeader}>
            <div className={styles.monitoringHeaderLeft}>
              <h3 className={`${styles.sectionTitle} ${styles.monitoringTitle}`}>Monitoring</h3>
              <Tooltip
                relationship="description"
                content="Shows recent per-device sync activity, latest data type updates, and success/fail status."
              >
                <button className={styles.iconButton} aria-label="About monitoring">
                  <InfoRegular style={{ fontSize: '12px' }} />
                </button>
              </Tooltip>
            </div>
            <div className={styles.monitoringHeaderRight}>
              {activitySummary && (
                <div className={styles.activitySummary}>
                  <span className={`${styles.summaryTag} ${styles.summaryTagOk}`}>
                    <CheckmarkCircleRegular style={{ fontSize: '14px' }} />
                    {activitySummary.ok} ok
                  </span>
                  <span className={`${styles.summaryTag} ${styles.summaryTagFail}`}>
                    <DismissCircleRegular style={{ fontSize: '14px' }} />
                    {activitySummary.fail} failed
                  </span>
                  <span className={`${styles.summaryTag} ${styles.summaryTagTotal}`}>{activitySummary.total} total</span>
                </div>
              )}
              <Button
                size="small"
                appearance="subtle"
                icon={<ArrowClockwiseRegular />}
                onClick={() => setActivityRefreshKey((v) => v + 1)}
                title="Refresh monitoring"
              />
            </div>
          </div>
          <div className={styles.monitoringColContent}>
            <RecentActivity key={activityRefreshKey} onSummary={setActivitySummary} />
          </div>
        </div>

        {/* ── Network Topology (Server + Client modes only) ── */}
        {appMode !== 'standalone' && (
          <div className={styles.section}>
            <NetworkTopologyWidget
              currentTime={currentTime}
              health={syncHealth}
              healthLoading={healthLoading}
              healthError={healthError}
              onRefreshOverview={fetchHealth}
            />
          </div>
        )}

      </div>
      <SyncLogDrawer open={syncLogOpen} onClose={() => setSyncLogOpen(false)} />
    </div>
  );
};
