/**
 * Design tokens for the T3000 React app.
 *
 * Moved here from the retired `config/theme.ts`: these are plain data (numbers,
 * strings, colour hex values) with no dependencies, so they belong to the theme
 * layer rather than to `config/`. `config/constants.ts` re-exports them, so
 * existing `@t3-react/config` consumers keep working.
 *
 * Note: the Fluent theme objects themselves live in `theme/`
 * (`lightTheme`, `darkTheme`, `azureTheme`). The old `t3000Theme`
 * (`createLightTheme(t3000BrandColors)`) was never passed to a
 * `FluentProvider` and has been removed rather than left as a second,
 * unused theme system.
 */

/**
 * Layout dimensions
 */
export const layoutDimensions = {
  topMenuHeight: 32,
  toolbarHeight: 60,
  statusBarHeight: 24,
  leftPanelMinWidth: 150,
  leftPanelDefaultWidth: 250,
  leftPanelMaxWidth: 400,
  breadcrumbHeight: 36,
  tabListHeight: 48,
} as const;

/**
 * Spacing tokens
 */
export const spacing = {
  xs: 4,
  sm: 8,
  md: 12,
  lg: 16,
  xl: 24,
  xxl: 32,
} as const;

/**
 * Typography tokens
 */
export const typography = {
  fontFamily:
    '"Segoe UI", -apple-system, BlinkMacSystemFont, "Roboto", "Helvetica Neue", sans-serif',
  fontSize: {
    xs: 11,
    sm: 12,
    md: 14,
    lg: 16,
    xl: 18,
    xxl: 20,
  },
  fontWeight: {
    normal: 400,
    medium: 500,
    semibold: 600,
    bold: 700,
  },
  lineHeight: {
    tight: 1.2,
    normal: 1.5,
    relaxed: 1.75,
  },
} as const;

/**
 * Border radius tokens
 */
export const borderRadius = {
  none: 0,
  sm: 2,
  md: 4,
  lg: 8,
  full: 9999,
} as const;

/**
 * Shadow tokens
 */
export const shadows = {
  sm: '0 1px 2px 0 rgba(0, 0, 0, 0.05)',
  md: '0 2px 4px 0 rgba(0, 0, 0, 0.1)',
  lg: '0 4px 6px -1px rgba(0, 0, 0, 0.1), 0 2px 4px -1px rgba(0, 0, 0, 0.06)',
  xl: '0 10px 15px -3px rgba(0, 0, 0, 0.1), 0 4px 6px -2px rgba(0, 0, 0, 0.05)',
} as const;

/**
 * Transition durations
 */
export const transitions = {
  fast: '150ms',
  normal: '200ms',
  slow: '300ms',
} as const;

/**
 * Z-index layers
 */
export const zIndex = {
  base: 0,
  dropdown: 1000,
  sticky: 1020,
  fixed: 1030,
  modalBackdrop: 1040,
  modal: 1050,
  popover: 1060,
  tooltip: 1070,
} as const;
