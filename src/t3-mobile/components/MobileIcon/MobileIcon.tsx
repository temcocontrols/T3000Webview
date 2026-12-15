/**
 * The mobile icon set — one outline family, single colour (currentColor).
 * Kept as raw paths so the shell never pulls a whole icon package for a phone.
 */

import React from 'react';

export type MobileIconName =
  | 'back'
  | 'bell'
  | 'moon'
  | 'sun'
  | 'kebab'
  | 'home'
  | 'inputs'
  | 'outputs'
  | 'variables'
  | 'more'
  | 'chevron'
  | 'down'
  | 'search'
  | 'alert'
  | 'check'
  | 'gear'
  | 'chart'
  | 'calendar'
  | 'code'
  | 'tag'
  | 'user'
  | 'device'
  | 'network'
  | 'layout'
  | 'gauge'
  | 'image'
  | 'screen'
  | 'spark'
  | 'server'
  | 'table'
  | 'list'
  | 'pin'
  | 'refresh'
  | 'download'
  | 'flag'
  | 'sliders'
  | 'frame'
  | 'chip';

const PATHS: Record<MobileIconName, string> = {
  back: '<path d="M12 5l-6 5 6 5" />',
  bell: '<path d="M10 2.8a5 5 0 00-5 5v3l-1.3 2.3a.6.6 0 00.5.9h11.6a.6.6 0 00.5-.9L15 10.8v-3a5 5 0 00-5-5zM8 16a2 2 0 004 0" />',
  moon: '<path d="M15.5 11.6A5.8 5.8 0 019.4 5 6.3 6.3 0 1015.5 11.6z" />',
  sun: '<circle cx="10" cy="10" r="3.4" /><path d="M10 2.4v1.8M10 15.8v1.8M2.4 10h1.8M15.8 10h1.8M4.6 4.6l1.3 1.3M14.1 14.1l1.3 1.3M15.4 4.6l-1.3 1.3M5.9 14.1l-1.3 1.3" />',
  kebab: '<circle cx="10" cy="4.6" r="1.3" fill="currentColor" stroke="none" /><circle cx="10" cy="10" r="1.3" fill="currentColor" stroke="none" /><circle cx="10" cy="15.4" r="1.3" fill="currentColor" stroke="none" />',
  home: '<path d="M3.5 9.2L10 3.6l6.5 5.6M5.4 8.3v7.6h9.2V8.3" />',
  inputs: '<path d="M2.5 10.5h3l2-6 3 11 2.5-8 1.5 3h3" />',
  outputs: '<path d="M3 6.5h14M3 13.5h14" /><circle cx="7" cy="6.5" r="1.8" fill="currentColor" stroke="none" /><circle cx="13" cy="13.5" r="1.8" fill="currentColor" stroke="none" />',
  variables: '<path d="M7.5 4H5v12h2.5M12.5 4H15v12h-2.5" />',
  more: '<path d="M3.5 6h13M3.5 10h13M3.5 14h9" />',
  chevron: '<path d="M8 4l6 6-6 6" />',
  down: '<path d="M6 8l4 4 4-4" />',
  search: '<circle cx="9" cy="9" r="4.6" /><path d="M12.6 12.6L16.5 16.5" />',
  alert: '<path d="M10 3.2l7 12.6H3zM10 8v3.6M10 13.7v.2" />',
  check: '<path d="M4.5 10.5l3.6 3.6 7.4-8.2" />',
  gear: '<circle cx="10" cy="10" r="2.6" /><path d="M10 2.6v2M10 15.4v2M2.6 10h2M15.4 10h2M4.8 4.8l1.4 1.4M13.8 13.8l1.4 1.4M15.2 4.8l-1.4 1.4M6.2 13.8l-1.4 1.4" />',
  chart: '<path d="M3 16.5V3.5M3 16.5h14" /><path d="M6.5 13l3-4 3 2.5 3.5-5" />',
  calendar: '<rect x="3.5" y="5" width="13" height="11" rx="2" /><path d="M3.5 8.5h13M7 3.2v3.2M13 3.2v3.2" />',
  code: '<path d="M7.5 6.5L4 10l3.5 3.5M12.5 6.5L16 10l-3.5 3.5" />',
  tag: '<path d="M3.5 9.4V4.2a.7.7 0 01.7-.7h5.2L16 10.1 10.1 16z" /><circle cx="6.9" cy="6.9" r="1.1" fill="currentColor" stroke="none" />',
  user: '<circle cx="10" cy="7" r="2.9" /><path d="M4.5 16.4c.7-2.7 2.9-4.2 5.5-4.2s4.8 1.5 5.5 4.2" />',
  device: '<rect x="4" y="3" width="12" height="14" rx="2" /><path d="M7.5 6.5h5M7.5 10h5M7.5 13.5h3" />',
  network: '<rect x="2.5" y="3.5" width="15" height="5" rx="1.4" /><rect x="2.5" y="11.5" width="15" height="5" rx="1.4" /><path d="M5.2 6h.2M5.2 14h.2" />',
  layout: '<rect x="3.2" y="3.2" width="5.6" height="5.6" rx="1.2" /><rect x="11.2" y="3.2" width="5.6" height="5.6" rx="1.2" /><rect x="3.2" y="11.2" width="5.6" height="5.6" rx="1.2" /><rect x="11.2" y="11.2" width="5.6" height="5.6" rx="1.2" />',
  gauge: '<path d="M3.4 14.4a7 7 0 1113.2 0" /><path d="M10 14l3.4-3.8" />',
  image: '<rect x="3" y="4" width="14" height="12" rx="1.8" /><path d="M3.4 13l4-3.6 3.2 2.8 2.6-2.2 3.4 3" /><circle cx="7.2" cy="7.6" r="1.1" fill="currentColor" stroke="none" />',
  screen: '<rect x="2.6" y="4.6" width="14.8" height="10.8" rx="1.6" /><path d="M7 17.4h6M10 15.4v2" />',
  spark: '<path d="M10 3l1.7 4.3L16 9l-4.3 1.7L10 15l-1.7-4.3L4 9l4.3-1.7z" />',
  server: '<rect x="3" y="3.6" width="14" height="5" rx="1.4" /><rect x="3" y="11.4" width="14" height="5" rx="1.4" /><path d="M5.8 6.1h.2M5.8 13.9h.2" />',
  table: '<rect x="3" y="4" width="14" height="12" rx="1.6" /><path d="M3 8h14M8.4 8v8M3 12h14" />',
  list: '<path d="M4 6.5h12M4 10h12M4 13.5h8.5" />',
  pin: '<path d="M10 16.6s5-4.6 5-8.1a5 5 0 10-10 0c0 3.5 5 8.1 5 8.1z" /><circle cx="10" cy="8.3" r="1.9" />',
  refresh: '<path d="M16.2 9.2A6.3 6.3 0 004.4 7.2M3.8 3.9v3.6h3.6M3.8 10.8a6.3 6.3 0 0011.8 2M16.2 16.1v-3.6h-3.6" />',
  download: '<path d="M10 3.6v8.2M6.6 8.9L10 12.3l3.4-3.4M4 15.6h12" />',
  flag: '<path d="M5 3.5v13" /><path d="M5 4.6h9l-2.1 3 2.1 3H5z" />',
  sliders: '<path d="M3 6.5h14M3 13.5h14" /><circle cx="7" cy="6.5" r="1.8" fill="currentColor" stroke="none" /><circle cx="13" cy="13.5" r="1.8" fill="currentColor" stroke="none" />',
  frame: '<rect x="3.4" y="3.6" width="13.2" height="12.8" rx="2" /><path d="M3.4 8.3h13.2M8.4 8.3v8.1" />',
  chip: '<rect x="6" y="6" width="8" height="8" rx="1.6" /><path d="M10 2.6v2.2M10 15.2v2.2M2.6 10h2.2M15.2 10h2.2" />',
};

export interface MobileIconProps {
  name: MobileIconName;
  size?: number;
  className?: string;
}

export const MobileIcon: React.FC<MobileIconProps> = ({ name, size = 20, className }) => (
  <svg
    className={className}
    width={size}
    height={size}
    viewBox="0 0 20 20"
    aria-hidden="true"
    focusable="false"
    fill="none"
    stroke="currentColor"
    strokeWidth={1.6}
    strokeLinecap="round"
    strokeLinejoin="round"
    dangerouslySetInnerHTML={{ __html: PATHS[name] }}
  />
);
