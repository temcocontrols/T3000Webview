// Re-exports: shared UI components accessible from all platforms via @t3-shared/components
export { ConfirmDialog } from '@t3-react/shared/components/ConfirmDialog';
export { DataTable } from '@t3-react/shared/components/DataTable';
export { EmptyState } from '@t3-react/shared/components/EmptyState';
export { ErrorBoundary } from '@t3-react/shared/components/ErrorBoundary';
export { GlobalMessageBar } from '@t3-react/shared/components/GlobalMessageBar';
export { LoadingSpinner } from '@t3-react/shared/components/LoadingSpinner';
// NotificationCenter exports a provider and a hook, not a component of that
// name — the old re-export here resolved to `undefined` for every consumer.
export { NotificationProvider, useNotification } from '@t3-react/shared/components/NotificationCenter';
export { SearchBox } from '@t3-react/shared/components/SearchBox';
export { StatusBar } from '@t3-react/shared/components/StatusBar';
export { SyncSettingsDrawer } from '@t3-react/shared/components/SyncSettingsDrawer';
export { SyncStatusBar } from '@t3-react/shared/components/SyncStatusBar';
