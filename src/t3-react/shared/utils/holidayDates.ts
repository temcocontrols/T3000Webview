/**
 * Holiday calendar dates and the panel's day-of-year bitmap.
 *
 * The panel keeps a holiday's dates as 46 bytes (`gp_DayState[panel][index]`,
 * `ANNUAL_CODE_SIZE` in `T3000\global_define.h`), i.e. 368 bits where bit n is
 * day n+1 of a non-leap year — see `AnnualRout_InsertDia.cpp`:
 *   day_in_year = day_in_this_year[month - 1] + day;
 *   byte = (day_in_year - 1) / 8;  bit = (day_in_year - 1) % 8;
 * `day_in_this_year` is built from `day_of_month`, so February always has 28
 * days: 02-29 does not exist on the panel.
 *
 * The webview shows and edits the list as text: "01-01,12-25".
 */

export const ANNUAL_CODE_SIZE = 46;

/** Day offset of the 1st of each month in a non-leap year (C++ `day_in_this_year`). */
const MONTH_START = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
const MONTH_DAYS = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/** Splits "01-01, 12-25" into trimmed, non-empty entries. */
export function splitDates(text: string): string[] {
  return String(text ?? '')
    .split(/[,;\s]+/)
    .map(part => part.trim())
    .filter(part => part.length > 0);
}

/** "MM-DD" -> day of year 1..365, or 0 when it is not a date the panel can hold. */
export function dateToDayOfYear(entry: string): number {
  const match = /^(\d{1,2})[-/](\d{1,2})$/.exec(entry.trim());
  if (!match) return 0;
  const month = Number(match[1]);
  const day = Number(match[2]);
  if (month < 1 || month > 12) return 0;
  if (day < 1 || day > MONTH_DAYS[month - 1]) return 0;
  return MONTH_START[month - 1] + day;
}

/** Day of year 1..365 -> "MM-DD". */
export function dayOfYearToDate(dayOfYear: number): string {
  if (dayOfYear < 1 || dayOfYear > 365) return '';
  let month = 12;
  while (month > 1 && MONTH_START[month - 1] >= dayOfYear) month--;
  const day = dayOfYear - MONTH_START[month - 1];
  return `${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')}`;
}

/**
 * Normalises edited text to "01-01,12-25" (sorted, de-duplicated).
 * Returns null when an entry is not a valid date, so the caller can refuse it
 * instead of silently dropping days.
 */
export function normalizeDates(text: string): string | null {
  const days = new Set<number>();
  for (const entry of splitDates(text)) {
    const day = dateToDayOfYear(entry);
    if (day === 0) return null;
    days.add(day);
  }
  return Array.from(days)
    .sort((a, b) => a - b)
    .map(dayOfYearToDate)
    .join(',');
}

/** "01-01,12-25" -> the 46 bytes the panel stores. */
export function datesToBitmap(text: string): number[] {
  const bytes = new Array<number>(ANNUAL_CODE_SIZE).fill(0);
  for (const entry of splitDates(text)) {
    const day = dateToDayOfYear(entry);
    if (day === 0) continue;
    const bit = day - 1;
    bytes[Math.floor(bit / 8)] |= 1 << bit % 8;
  }
  return bytes;
}

/** The 46 bytes the panel stores -> "01-01,12-25". */
export function bitmapToDates(bitmap: unknown): string {
  if (!Array.isArray(bitmap) || bitmap.length === 0) return '';
  const dates: string[] = [];
  for (let day = 1; day <= 365; day++) {
    const bit = day - 1;
    const value = Number(bitmap[Math.floor(bit / 8)] ?? 0);
    if ((value >> bit % 8) & 1) dates.push(dayOfYearToDate(day));
  }
  return dates.join(',');
}
