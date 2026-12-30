/**
 * Holiday calendar dialog - the webview twin of the desktop "insert days"
 * window (AnnualRout_InsertDia.cpp): twelve months of the year, click a day to
 * select it, arrows change the year.
 *
 * The panel keeps a holiday's dates as a 46-byte day-of-year bitmap of a
 * non-leap year (gp_DayState[panel][index]), so February always shows 28 days
 * and the selected set is month-day only - the year is just for orientation.
 */

import React, { useEffect, useMemo, useState } from 'react';
import { Text } from '@fluentui/react-components';
import styles from './HolidaysPage.module.css';
import { normalizeDates, splitDates, dayOfYearToDate, dateToDayOfYear } from '@t3-react/shared/utils/holidayDates';

const MONTH_NAMES = [
  'January', 'February', 'March', 'April', 'May', 'June',
  'July', 'August', 'September', 'October', 'November', 'December',
];
const DAY_NAMES = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
// Non-leap month lengths - same as day_of_month[] in global_define.h
const MONTH_DAYS = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

interface HolidayCalendarDialogProps {
  holidayId: string;
  /** current dates, "01-01,12-25" */
  dates: string;
  saving?: boolean;
  onSave: (dates: string) => void;
  onCancel: () => void;
}

export const HolidayCalendarDialog: React.FC<HolidayCalendarDialogProps> = ({
  holidayId, dates, saving, onSave, onCancel,
}) => {
  const [year, setYear] = useState(() => new Date().getFullYear());
  const [selected, setSelected] = useState<Set<string>>(() => new Set(splitDates(dates).map(d => dayOfYearToDate(dateToDayOfYear(d))).filter(Boolean)));

  // Re-sync when another holiday is opened while the dialog stays mounted
  useEffect(() => {
    setSelected(new Set(splitDates(dates).map(d => dayOfYearToDate(dateToDayOfYear(d))).filter(Boolean)));
  }, [dates, holidayId]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onCancel();
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [onCancel]);

  const toggleDay = (key: string) => {
    setSelected(prev => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key); else next.add(key);
      return next;
    });
  };

  // Month-day keys sorted, ready for the panel
  const selectedText = useMemo(
    () => normalizeDates(Array.from(selected).join(',')) ?? '',
    [selected]
  );

  return (
    <div className={styles.modalOverlay} onMouseDown={onCancel}>
      <div
        className={`${styles.modal} ${styles.calendarModal}`}
        role="dialog"
        aria-modal="true"
        aria-label={`Holiday calendar ${holidayId}`}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className={styles.modalHeader}>
          <span>Holidays{holidayId ? ` - ${holidayId}` : ''}</span>
          <button className={styles.modalClose} onClick={onCancel} aria-label="Close">×</button>
        </div>

        <div className={styles.modalBody}>
          <div className={styles.calendarMonths}>
            {MONTH_NAMES.map((name, monthIndex) => {
              const dayCount = MONTH_DAYS[monthIndex];
              // weekday of the 1st - computed on the shown year, non-leap month lengths
              const firstWeekday = new Date(year, monthIndex, 1).getDay();
              return (
                <div key={name} className={styles.calendarMonth}>
                  <div className={styles.calendarMonthHead}>
                    {monthIndex === 0 && (
                      <button
                        className={styles.calendarArrow}
                        onClick={() => setYear(y => y - 1)}
                        aria-label="Previous year"
                        title="Previous year"
                      >
                        ◀
                      </button>
                    )}
                    <span>{name} {year}</span>
                    {monthIndex === 3 && (
                      <button
                        className={styles.calendarArrow}
                        onClick={() => setYear(y => y + 1)}
                        aria-label="Next year"
                        title="Next year"
                      >
                        ▶
                      </button>
                    )}
                  </div>
                  <div className={styles.calendarWeekdays}>
                    {DAY_NAMES.map(d => (
                      <span key={d} className={styles.calendarWeekday}>{d}</span>
                    ))}
                  </div>
                  <div className={styles.calendarDays}>
                    {Array.from({ length: firstWeekday }, (_, i) => (
                      <span key={`blank-${i}`} className={styles.calendarBlank} />
                    ))}
                    {Array.from({ length: dayCount }, (_, i) => {
                      const day = i + 1;
                      const key = `${String(monthIndex + 1).padStart(2, '0')}-${String(day).padStart(2, '0')}`;
                      const isOn = selected.has(key);
                      return (
                        <button
                          key={key}
                          className={isOn ? styles.calendarDayOn : styles.calendarDay}
                          onClick={() => toggleDay(key)}
                          aria-pressed={isOn}
                          title={key}
                        >
                          {day}
                        </button>
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <div className={styles.modalFooter}>
          <Text size={200} className={styles.calendarSummary}>
            {selectedText || 'No day selected'}
          </Text>
          <button className={styles.secondaryButton} onClick={onCancel} disabled={saving}>
            Cancel
          </button>
          <button
            className={styles.primaryButton}
            onClick={() => onSave(selectedText)}
            disabled={saving}
          >
            Save
          </button>
        </div>
      </div>
    </div>
  );
};

export default HolidayCalendarDialog;
