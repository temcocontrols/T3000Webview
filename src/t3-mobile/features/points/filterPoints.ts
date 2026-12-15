/**
 * The list filter, kept pure so it can be tested without a DOM.
 * Used by PointList for the search box and the filter chips.
 */

export interface FilterablePoint {
  title: string;
  subtitle: string;
  pointId: string;
  manual: boolean;
  analog: boolean;
  alarm?: boolean;
}

export type PointFilter = 'all' | 'manual' | 'analog' | 'digital';

export const filterPoints = <T extends FilterablePoint>(
  items: T[],
  search: string,
  filter: PointFilter,
): T[] => {
  const needle = search.trim().toLowerCase();
  return items.filter((item) => {
    if (filter === 'manual' && !item.manual) return false;
    if (filter === 'analog' && !item.analog) return false;
    if (filter === 'digital' && item.analog) return false;
    if (!needle) return true;
    return (
      item.title.toLowerCase().includes(needle) ||
      item.subtitle.toLowerCase().includes(needle) ||
      item.pointId.toLowerCase().includes(needle)
    );
  });
};
