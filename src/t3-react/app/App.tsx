/**
 * T3000 React Application
 *
 * Main App component with routing and providers
 */

import React from 'react';
import { HashRouter, Routes, Route, Navigate } from 'react-router-dom';
import { FluentProvider, webLightTheme, webDarkTheme, Spinner } from '@fluentui/react-components';
import { ErrorBoundary } from '../shared/components/ErrorBoundary';
import { ThemeProvider } from '../theme/ThemeProvider';
import { NotificationProvider } from '../shared/components/NotificationCenter';
import { CsvOperationsProvider } from '../shared/context/CsvOperationsContext';
import { MainLayout } from '../layout/MainLayout';
import { MinimalLayout } from '../layout/MinimalLayout';
import { ReportLayout } from '../layout/ReportLayout';
import { DesignerLayout } from '../layout/DesignerLayout';
import { DesignerRouteFallback } from '../features/designer/pages/DesignerRouteFallback';
import { useDeviceTreeStore } from '../features/devices/store/deviceTreeStore';
import { useAppConfigStore } from '../store/appConfigStore';
import { createResponsiveRoute } from '@t3-shared/core/router/ViewRouter';
import { MobileOnlyRoute } from '../../t3-mobile/layout/MobileOnlyRoute';
import styles from './App.module.css';

// Lazy load pages from features
const DashboardPage = React.lazy(() =>
  import('../features/dashboard/pages/DashboardPage').then((m) => ({ default: m.DashboardPage }))
);
const TrendDashboardPage = React.lazy(() =>
  import('../features/dashboard/pages/TrendDashboardPage').then((m) => ({ default: m.TrendDashboardPage }))
);
const InputsPage = React.lazy(() =>
  import('../features/inputs/pages/InputsPage').then((m) => ({ default: m.InputsPage }))
);
const OutputsPage = React.lazy(() =>
  import('../features/outputs/pages/OutputsPage').then((m) => ({ default: m.OutputsPage }))
);
const VariablesPage = React.lazy(() =>
  import('../features/variables/pages/VariablesPage').then((m) => ({ default: m.VariablesPage }))
);
const ProgramsPage = React.lazy(() =>
  import('../features/programs/pages/ProgramsPage').then((m) => ({ default: m.ProgramsPage }))
);
const PIDLoopsPage = React.lazy(() =>
  import('../features/pidloops/pages/PIDLoopsPage')
);
const GraphicsPage = React.lazy(() =>
  import('../features/graphics/pages/GraphicsPage').then((m) => ({ default: m.GraphicsPage }))
);
const SchedulesPage = React.lazy(() =>
  import('../features/schedules/pages/SchedulesPage')
);
const HolidaysPage = React.lazy(() =>
  import('../features/schedules/pages/HolidaysPage').then((m) => ({ default: m.HolidaysPage }))
);
const TrendLogsPage = React.lazy(() =>
  import('../features/trendlogs/pages/TrendlogsPage').then((m) => ({ default: m.TrendLogsPage }))
);
const TrendPolicyPage = React.lazy(() =>
  import('../features/trendlogs/pages/TrendPolicyPage').then((m) => ({ default: m.TrendPolicyPage }))
);
const AlarmsPage = React.lazy(() =>
  import('../features/alarms/pages/AlarmsPage')
);
const NetworkPage = React.lazy(() =>
  import('../features/network/pages/NetworkPage').then((m) => ({ default: m.NetworkPage }))
);
const ArrayPage = React.lazy(() =>
  import('../features/array/pages/ArrayPage')
);
const TablesPage = React.lazy(() =>
  import('../features/tables/pages/TablesPage').then((m) => ({ default: m.TablesPage }))
);
const UsersPage = React.lazy(() =>
  import('../features/users/pages/UsersPage').then((m) => ({ default: m.UsersPage }))
);
const CustomUnitsPage = React.lazy(() =>
  import('../features/customUnits/pages/CustomUnitsPage').then((m) => ({ default: m.CustomUnitsPage }))
);
const SettingsPageResponsive = React.lazy(() =>
  Promise.all([
    import('../features/settings/pages/SettingsPage'),
    import('../../t3-mobile/features/settings/pages/SettingsPageMobile').then(m => m.SettingsPageMobile),
  ]).then(([DesktopModule, MobileComp]) => {
    const DesktopComp = DesktopModule.default as React.ComponentType;
    const ResponsiveWrapper: React.FC = () => {
      const [isMobile, setIsMobile] = React.useState(() => window.innerWidth < 1200);
      React.useEffect(() => {
        const handler = () => setIsMobile(window.innerWidth < 1200);
        window.addEventListener('resize', handler);
        return () => window.removeEventListener('resize', handler);
      }, []);
      return isMobile ? React.createElement(MobileComp) : React.createElement(DesktopComp);
    };
    return { default: ResponsiveWrapper };
  })
);
const DiscoverPage = React.lazy(() =>
  import('../features/discover/pages/DiscoverPage').then((m) => ({ default: m.DiscoverPage }))
);

// Phone-only routes: the dock's Home and More, and the point/range pair the
// mobile lists open. They render inside the mobile shell (MainLayout branch).
const MobileHomePage = React.lazy(() =>
  import('../../t3-mobile/pages/HomePageMobile').then((m) => ({ default: m.HomePageMobile }))
);
const MobileMorePage = React.lazy(() =>
  import('../../t3-mobile/pages/MorePageMobile').then((m) => ({ default: m.MorePageMobile }))
);
const MobilePointPage = React.lazy(() =>
  import('../../t3-mobile/features/points/pages/PointPageMobile').then((m) => ({ default: m.PointPageMobile }))
);
const MobileRangePage = React.lazy(() =>
  import('../../t3-mobile/features/points/pages/RangePageMobile').then((m) => ({ default: m.RangePageMobile }))
);
const MobileDevicesPage = React.lazy(() =>
  import('../../t3-mobile/pages/DevicesPageMobile').then((m) => ({ default: m.DevicesPageMobile }))
);
const MobileDashboardPage = React.lazy(() =>
  import('../../t3-mobile/features/dashboard/pages/DashboardPageMobile').then((m) => ({
    default: m.DashboardPageMobile,
  }))
);
const MobileSchedulesPage = React.lazy(() =>
  import('../../t3-mobile/features/schedules/pages/SchedulesPageMobile').then((m) => ({
    default: m.SchedulesPageMobile,
  }))
);
const MobileSchedulePage = React.lazy(() =>
  import('../../t3-mobile/features/schedules/pages/SchedulePageMobile').then((m) => ({
    default: m.SchedulePageMobile,
  }))
);
const MobileProgramsPage = React.lazy(() =>
  import('../../t3-mobile/features/programs/pages/ProgramsPageMobile').then((m) => ({
    default: m.ProgramsPageMobile,
  }))
);
const MobileProgramPage = React.lazy(() =>
  import('../../t3-mobile/features/programs/pages/ProgramPageMobile').then((m) => ({
    default: m.ProgramPageMobile,
  }))
);
const MobilePidLoopsPage = React.lazy(() =>
  import('../../t3-mobile/features/pidloops/pages/PidLoopsPageMobile').then((m) => ({
    default: m.PidLoopsPageMobile,
  }))
);
const MobilePidLoopPage = React.lazy(() =>
  import('../../t3-mobile/features/pidloops/pages/PidLoopPageMobile').then((m) => ({
    default: m.PidLoopPageMobile,
  }))
);
/**
 * `/t3000` is the phone's Home; `/t3000/dashboard` is the phone's faceplate page.
 * Both render the desktop dashboard on a wide screen.
 */
const HomeResponsive = createResponsiveRoute(DashboardPage, MobileHomePage);
const DashboardResponsive = createResponsiveRoute(DashboardPage, MobileDashboardPage);

/** `/t3000/devices` is the phone's device picker; wide screens get Discover. */
const DevicesResponsive = createResponsiveRoute(DiscoverPage, MobileDevicesPage);
/** `/t3000/schedules` is the phone's schedule list; the schedule pages hang off it. */
const SchedulesResponsive = createResponsiveRoute(SchedulesPage, MobileSchedulesPage);
/** `/t3000/programs` is the phone's program list; the program page hangs off it. */
const ProgramsResponsive = createResponsiveRoute(ProgramsPage, MobileProgramsPage);
/** `/t3000/pidloops` is the phone's PID loop list; the loop page hangs off it. */
const PidLoopsResponsive = createResponsiveRoute(PIDLoopsPage, MobilePidLoopsPage);

const loading = <div>Loading...</div>;

/** Phone-only pages: on a wide screen they send the user back to the list. */
const mobileOnly = (node: React.ReactNode, to: string) => (
  <MobileOnlyRoute to={to}>
    <React.Suspense fallback={loading}>{node}</React.Suspense>
  </MobileOnlyRoute>
);
const BuildingsPage = React.lazy(() =>
  import('../features/buildings/pages/BuildingsPage').then((m) => ({ default: m.BuildingsPage }))
);
const HaystackTagsPage = React.lazy(() =>
  import('../features/haystack/pages/HaystackTagsPage').then((m) => ({ default: m.HaystackTagsPage }))
);
const CustomTagsPage = React.lazy(() =>
  import('../features/haystack/pages/CustomTagsPage').then((m) => ({ default: m.CustomTagsPage }))
);
const AutoTaggingMcpPage = React.lazy(() =>
  import('../features/haystack/pages/AutoTaggingMcpPage')
);
const FddPage = React.lazy(() =>
  import('../features/fdd/pages/FddPage')
);
// Unified Designer shell — additive. The legacy routes below keep rendering their own pages.
const DesignerPage = React.lazy(() =>
  import('../features/designer').then((m) => ({ default: m.DesignerPage }))
);

/** P4 — legacy route → unified designer path (see `router/legacyRedirects.ts`). */
import { LegacyDesignerRedirect } from './router/LegacyDesignerRedirect';
const DocumentationPage = React.lazy(() =>
  import('../features/documentation/pages/DocumentationPage').then((m) => ({ default: m.DocumentationPage }))
);
const ReportPage = React.lazy(() =>
  import('../features/report/pages/ReportPage').then((m) => ({ default: m.ReportPage }))
);
const ReportHistoryPage = React.lazy(() =>
  import('../features/report/pages/ReportHistoryPage').then((m) => ({ default: m.ReportHistoryPage }))
);
const FluentUIV9Page = React.lazy(() =>
  import('../features/developer/pages/FluentUIV9Page').then((m) => ({ default: m.FluentUIV9Page }))
);

// Develop section - special layout
const DevelopLayoutWrapper = React.lazy(() =>
  import('../features/develop/layout/DevelopLayoutWrapper').then((m) => ({ default: m.DevelopLayoutWrapper }))
);
const DevelopLayout = React.lazy(() =>
  import('../features/develop/layout/DevelopLayout').then((m) => ({ default: m.DevelopLayout }))
);
const FileBrowserPage = React.lazy(() =>
  import('../features/develop/pages/FileBrowserPage').then((m) => ({ default: m.FileBrowserPage }))
);
const DatabaseViewerPage = React.lazy(() =>
  import('../features/develop/pages/DatabaseViewerPage').then((m) => ({ default: m.DatabaseViewerPage }))
);
const TransportTesterPage = React.lazy(() =>
  import('../features/develop/pages/TransportTesterPage').then((m) => ({ default: m.TransportTesterPage }))
);
const LogsPage = React.lazy(() =>
  import('../features/logs/pages/LogsPage').then((m) => ({ default: m.LogsPage }))
);
const SyncConfigurationPage = React.lazy(() =>
  import('../features/develop/pages/SyncConfigurationPage').then((m) => ({ default: m.SyncConfigurationPage }))
);
const DatabaseConfigPage = React.lazy(() =>
  import('../features/database/pages/DatabaseConfigPage')
);
const TrendChartPage = React.lazy(() =>
  import('../features/trendlogs/pages/TrendChartPage').then((m) => ({ default: m.TrendChartPage }))
);
const AiChatPage = React.lazy(() =>
  import('../features/ai-chat').then((m) => ({ default: m.AiChatPage }))
);
const McpServerPage = React.lazy(() =>
  import('../features/ai-chat').then((m) => ({ default: m.McpServerPage }))
);

// Design Hub — unified design center
const DesignHubPage = React.lazy(() =>
  import('../features/design-hub').then((m) => ({ default: m.DesignHubPage }))
);
const ProjectDetailPage = React.lazy(() =>
  import('../features/design-hub/pages/ProjectDetailPage').then((m) => ({ default: m.ProjectDetailPage }))
);

/**
 * DISABLED 2026-09-30 — the view switcher is parked, so this page is not routed. Uncomment to restore;
 * the replacement is a WEBVIEW button in the T3000 app (see `docs/internal/features/view-switcher.md`).
 *
 * It stood in for both apps: the classic root (`#/`) redirected here while the choice was unknown (the inline
 * script in `index.html`), and both UIs' *Help ▸ Switch View* pointed here. Contracts live in
 * `src/shared/uiFlavor.ts`.
 */
// const UiSwitchPage = React.lazy(() =>
//   import('../features/ui-switch/pages/UiSwitchPage').then((m) => ({ default: m.UiSwitchPage }))
// );

/**
 * This app has no login of its own, by design.
 *
 * The cloud sign-in flow (WebSocket hand-off + `/api/login` opening a browser) belongs to the
 * legacy Vue tree, which still serves it from `t3-vue/pages/LoginPage.vue`. The React view runs
 * inside T3000 as a single-operator local UI and talks only to `/api/t3_device/*`, `/api/develop/*`
 * and `/api/database/*`, none of which require a credential.
 *
 * A `ProtectedRoute` used to live here, redirecting to `/login` when a scaffold store said the
 * user was not signed in. It was disabled from the start because that store could never sign
 * anyone in, and it stayed as a TODO — while any attempt to enable it would have redirected to a
 * route that does not exist and looped. Do not reintroduce it without also porting a login route,
 * a working `authStore` and a bypass for the embedded host (`window.chrome?.webview`).
 */

/**
 * Main App Component
 */
export const App: React.FC = () => {
  const [theme] = React.useState<'light' | 'dark'>('light');
  const fetchDevices = useDeviceTreeStore((s) => s.fetchDevices);
  const loadAppConfig = useAppConfigStore((s) => s.load);

  // Build identity of this exe (AppConfig.props → action 23 → GET /api/app-config): sets the
  // document title when the host provides one, leaves today's title alone otherwise.
  React.useEffect(() => {
    loadAppConfig();
  }, [loadAppConfig]);

  // Listen for view-refresh event (from Header refresh button / F2)
  React.useEffect(() => {
    const handler = () => {
      fetchDevices();
    };
    window.addEventListener('view-refresh', handler);
    return () => window.removeEventListener('view-refresh', handler);
  }, [fetchDevices]);


  return (
    <div className={styles.appContainer}>
      <ThemeProvider>
        <FluentProvider theme={theme === 'light' ? webLightTheme : webDarkTheme}>
          <NotificationProvider>
            <CsvOperationsProvider>
              <ErrorBoundary>
                <HashRouter>
                  <Routes>
                    {/* Report an Issue — its own shell. The Report menu in the header drives the
                        page, so this page must render under a layout that has the menu bar. */}
                    <Route
                      path="/t3000/report"
                      element={<ReportLayout />}
                    >
                      <Route
                        index
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <ReportPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="history"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <ReportHistoryPage />
                          </React.Suspense>
                        }
                      />
                      <Route path="*" element={<Navigate to="/t3000/report" replace />} />
                    </Route>

                    {/* T3000 Routes - all render inside the main layout. */}
                    <Route
                      path="/t3000"
                      element={<MainLayout />}
                    >
                      {/* Nested routes */}
                      <Route
                        index
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <HomeResponsive />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="dashboard"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <DashboardResponsive />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="trend-dashboard"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <TrendDashboardPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="inputs"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <InputsPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="outputs"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <OutputsPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="variables"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <VariablesPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="programs"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <ProgramsResponsive />
                          </React.Suspense>
                        }
                      />
                      {/* Phone-only program page: `/t3000/programs/3` opens one
                          program for viewing and editing. The code editor stays on
                          the desktop side. */}
                      <Route
                        path="programs/:index"
                        element={mobileOnly(<MobileProgramPage />, '/t3000/programs')}
                      />
                      <Route
                        path="pidloops"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <PidLoopsResponsive />
                          </React.Suspense>
                        }
                      />
                      {/* Phone-only PID loop page: `/t3000/pidloops/3` opens one loop. */}
                      <Route
                        path="pidloops/:index"
                        element={mobileOnly(<MobilePidLoopPage />, '/t3000/pidloops')}
                      />
                      <Route
                        path="graphics"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <GraphicsPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="schedules"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <SchedulesResponsive />
                          </React.Suspense>
                        }
                      />
                      {/* Phone-only schedule page: `/t3000/schedules/3` opens the one
                          schedule for viewing and editing. The weekly time grid stays
                          on the desktop side. */}
                      <Route
                        path="schedules/:index"
                        element={mobileOnly(<MobileSchedulePage />, '/t3000/schedules')}
                      />
                      <Route
                        path="holidays"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <HolidaysPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="trendlogs"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <TrendLogsPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="trend-policy"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <TrendPolicyPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="alarms"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <AlarmsPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="network"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <NetworkPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="array"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <ArrayPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="tables"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <TablesPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="users"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <UsersPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="custom-units"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <CustomUnitsPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="settings"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <SettingsPageResponsive />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="discover"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <DiscoverPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="devices"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <DevicesResponsive />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="buildings"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <BuildingsPage />
                          </React.Suspense>
                        }
                      />
                      {/* The developer tools moved into the Developer Tools page
                          (`/t3000/develop`, no device tree); the old URLs land there. */}
                      <Route path="developer/sync" element={<Navigate to="/t3000/develop/sync" replace />} />
                      <Route path="developer/fluentui-v9" element={<Navigate to="/t3000/develop/fluentui-v9" replace />} />
                      <Route
                        path="database/config"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <DatabaseConfigPage />
                          </React.Suspense>
                        }
                      />

                      <Route
                        path="haystack-tags"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <HaystackTagsPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="custom-tags"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <CustomTagsPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="auto-tagging"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <AutoTaggingMcpPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="fdd"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <FddPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="ai-assistant/mcp"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <McpServerPage />
                          </React.Suspense>
                        }
                      />

                      {/* Phone-only pages. Each one stays inside the route family it
                          belongs to (/t3000/inputs/3 is the point page), and a wide
                          screen is sent back to the list it came from. */}
                      <Route path="more" element={mobileOnly(<MobileMorePage />, '/t3000')} />
                      <Route path="inputs/:index" element={mobileOnly(<MobilePointPage kind="input" />, '/t3000/inputs')} />
                      <Route path="inputs/:index/range" element={mobileOnly(<MobileRangePage kind="input" />, '/t3000/inputs')} />
                      <Route path="outputs/:index" element={mobileOnly(<MobilePointPage kind="output" />, '/t3000/outputs')} />
                      <Route path="outputs/:index/range" element={mobileOnly(<MobileRangePage kind="output" />, '/t3000/outputs')} />
                      <Route path="variables/:index" element={mobileOnly(<MobilePointPage kind="variable" />, '/t3000/variables')} />
                      <Route path="variables/:index/range" element={mobileOnly(<MobileRangePage kind="variable" />, '/t3000/variables')} />

                      {/* Develop Routes - Special layout with left navigation */}
                    </Route>

                    {/* HVAC Designer, Documentation & AI Chat - Minimal layout with just top menu bar */}
                    <Route path="/t3000" element={<MinimalLayout />}>
                      <Route
                        path="ai-chat"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <AiChatPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="trends/chart"
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <TrendChartPage />
                          </React.Suspense>
                        }
                      />
                      {/* P4 — the legacy HVAC route now lands on the unified shell (query preserved).
                          The redirect keeps `/t3000/hvac-designer/<id>` links working forever. */}
                      <Route path="hvac-designer/:graphicId?" element={<LegacyDesignerRedirect />} />
                      {/* Unified Designer: one *main layout* for every document kind, nested inside
                          MinimalLayout so the 32 px app menu bar above it stays exactly where it is
                          (it belongs to the app, not to the designer). The layout owns the areas —
                          top / left / middle / right (+ dock, status) — and the document is rendered
                          into the middle area through the index route's `<Outlet/>`. */}
                      <Route path="designer/:kind/:id?" element={<DesignerLayout />}>
                        {/* The designer's **one** loading state: this boundary wraps the route element
                            (the lazy `DesignerPage`) *and* the host chunk inside it, since `DesignerPage`
                            has no boundary of its own any more. The fallback names the document from the
                            URL (`Loading HVAC Drawing…`), the same wording the document uses later for its
                            own data wait, so the sentence never changes while the page loads. */}
                        <Route
                          index
                          element={
                            <React.Suspense fallback={<DesignerRouteFallback />}>
                              <DesignerPage />
                            </React.Suspense>
                          }
                        />
                      </Route>
                      {/* P5 — the LCD/simulator page is now the `lcd-ui` document on the shell. */}
                      <Route path="tstat10-simulator" element={<LegacyDesignerRedirect />} />
                      <Route
                        path="documentation/*"
                        element={
                          <React.Suspense fallback={
                            <div className={styles.suspenseLoaderDocs}>
                              <Spinner size="tiny" />
                              <span className={styles.suspenseLoaderTextDocs}>Loading...</span>
                            </div>
                          }>
                            <DocumentationPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="design"
                        element={
                          <React.Suspense
                            fallback={
                              <div style={{ display: 'flex', alignItems: 'center', gap: 8, padding: '16px 20px' }}>
                                <Spinner size="tiny" />
                                <span style={{ fontSize: 12, color: '#616161' }}>Loading Design Hub ...</span>
                              </div>
                            }
                          >
                            <DesignHubPage />
                          </React.Suspense>
                        }
                      />
                      <Route
                        path="design/projects/:id"
                        element={
                          <React.Suspense fallback={<div>Loading project ...</div>}>
                            <ProjectDetailPage />
                          </React.Suspense>
                        }
                      />
                      {/* P4 — `/t3000/eez` lands on the LVGL document. `?open=`, `?new=`, `?examples=`,
                          `?svg=1` and `?svgDiff=1` are part of the query and are carried over verbatim. */}
                      <Route path="eez" element={<LegacyDesignerRedirect />} />

                      {/* Real fallback for unknown `/t3000/*` paths (previously a blank screen). */}
                      <Route path="*" element={<Navigate to="/t3000" replace />} />
                    </Route>

                    {/* Develop Routes - Separate from t3000, no device tree */}
                    <Route
                      path="/t3000/develop"
                      element={
                        <React.Suspense fallback={<div>Loading...</div>}>
                          <DevelopLayoutWrapper />
                        </React.Suspense>
                      }
                    >
                      <Route
                        element={
                          <React.Suspense fallback={<div>Loading...</div>}>
                            <DevelopLayout />
                          </React.Suspense>
                        }
                      >
                        <Route
                          index
                          element={<Navigate to="/t3000/develop/files" replace />}
                        />
                        <Route
                          path="files"
                          element={
                            <React.Suspense fallback={<div>Loading...</div>}>
                              <FileBrowserPage />
                            </React.Suspense>
                          }
                        />
                        <Route
                          path="database"
                          element={
                            <React.Suspense fallback={<div>Loading...</div>}>
                              <DatabaseViewerPage />
                            </React.Suspense>
                          }
                        />
                        <Route
                          path="transport"
                          element={
                            <React.Suspense fallback={<div>Loading...</div>}>
                              <TransportTesterPage />
                            </React.Suspense>
                          }
                        />
                        <Route
                          path="sync"
                          element={
                            <React.Suspense fallback={<div>Loading...</div>}>
                              <SyncConfigurationPage />
                            </React.Suspense>
                          }
                        />
                        <Route
                          path="logs"
                          element={
                            <React.Suspense fallback={<div>Loading...</div>}>
                              <LogsPage />
                            </React.Suspense>
                          }
                        />
                        <Route
                          path="fluentui-v9"
                          element={
                            <React.Suspense fallback={<div>Loading...</div>}>
                              <FluentUIV9Page />
                            </React.Suspense>
                          }
                        />
                      </Route>
                    </Route>

                    {/*
                     * DISABLED 2026-09-30 — view switcher parked (`docs/internal/features/view-switcher.md`);
                     * uncomment this block to restore it.
                     *
                     * View switcher — deliberately outside every layout: no menu bar, no device tree, no
                     * panels. It is shown before the user has chosen a view, so it cannot depend on either
                     * app's chrome. A static path outranks the `/t3000` branch's `*` child, so it wins here.
                     *
                     * <Route
                     *   path="/t3000/ui-switch"
                     *   element={
                     *     <React.Suspense fallback={<div>Loading...</div>}>
                     *       <UiSwitchPage />
                     *     </React.Suspense>
                     *   }
                     * />
                     */}

                    {/* Fallback route */}
                  </Routes>
                </HashRouter>
              </ErrorBoundary>
            </CsvOperationsProvider>
          </NotificationProvider>
        </FluentProvider>
      </ThemeProvider>
    </div>
  );
};
