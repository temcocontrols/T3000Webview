/**
 * Config Index
 * Central export point for all configuration files
 */

export * from './menuConfig';
export * from './toolbarConfig';
export * from './contextMenuConfig';
// Design tokens now live in the theme layer (`theme/tokens.ts`) and are
// re-exported by `./constants`; this barrel no longer has its own `./theme`.
export * from './constants';
