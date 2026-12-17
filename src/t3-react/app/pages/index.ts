/**
 * Page Components Index
 * Central export for all feature pages
 */

// Home/Dashboard
export { HomePage } from '../../features/dashboard/pages/HomePage';
export { DashboardPage } from '../../features/dashboard/pages/DashboardPage';
export { TrendDashboardPage } from '../../features/dashboard/pages/TrendDashboardPage';

// Device Points
export { InputsPage } from '../../features/inputs/pages/InputsPage';
export { OutputsPage } from '../../features/outputs/pages/OutputsPage';
export { VariablesPage } from '../../features/variables/pages/VariablesPage';

// Programming
export { ProgramsPage } from '../../features/programs/pages/ProgramsPage';
export { default as PIDLoopsPage } from '../../features/pidloops/pages/PIDLoopsPage';

// Time & Scheduling
export { default as SchedulesPage } from '../../features/schedules/pages/SchedulesPage';
export { HolidaysPage } from '../../features/schedules/pages/HolidaysPage';

// Haystack
export { HaystackTagsPage } from '../../features/haystack/pages/HaystackTagsPage';
export { default as AutoTaggingMcpPage } from '../../features/haystack/pages/AutoTaggingMcpPage';

// FDD (Fault Detection & Diagnostics)
export { default as FddPage } from '../../features/fdd/pages/FddPage';

// AI Assistant
export { default as McpServerPage } from '../../features/ai-chat/pages/McpServerPage';

// Monitoring
export { TrendLogsPage } from '../../features/trendlogs/pages/TrendlogsPage';
export { TrendChartPage } from '../../features/trendlogs/pages/TrendChartPage';
export { TrendPolicyPage } from '../../features/trendlogs/pages/TrendPolicyPage';
export { default as AlarmsPage } from '../../features/alarms/pages/AlarmsPage';

// Configuration
export { SettingsPage } from '../../features/settings/pages/SettingsPage';
export { NetworkPage } from '../../features/network/pages/NetworkPage';
export { default as ArrayPage } from '../../features/array/pages/ArrayPage';

// Graphics
export { GraphicsPage } from '../../features/graphics/pages/GraphicsPage';

// Discovery
export { DiscoverPage } from '../../features/discover/pages/DiscoverPage';
export { BuildingsPage } from '../../features/buildings/pages/BuildingsPage';

// Simulator
export { Tstat10SimulatorPage } from '../../features/tstat10-simulator/pages/Tstat10SimulatorPage';

// Database
export { DatabaseConfigPage } from '../../features/database/pages/DatabaseConfigPage';
