/**
 * SchedulesPageMobile — `/t3000/schedules` on a phone, built like the Inputs
 * list: search pill, filter chips, one row per schedule, and a muted note.
 * Tapping a row opens the schedule page (`/t3000/schedules/:index`), where the
 * fields and the weekly times are viewed and edited.
 */

import React, { useCallback, useMemo } from 'react';
import { useNavigate } from 'react-router-dom';
import { useSchedulesPage } from '@t3-shared/features/schedules/hooks/useSchedulesPage';
import {
  holidayNumber,
  onOffText,
  scheduleIndexOf,
} from '@t3-shared/features/schedules/services/scheduleApi';
import { autoManualCode, isAutoMode } from '@t3-shared/utils/autoManual';
import { useMobilePage } from '../../../layout/MobilePageContext';
import { ScheduleList, type ScheduleListItem } from '../components/ScheduleList';

export const SchedulesPageMobile: React.FC = () => {
  const navigate = useNavigate();
  const {
    schedules,
    loading,
    error,
    refreshing,
    selectedDevice,
    refreshFromDevice,
    updateSchedule,
  } = useSchedulesPage();

  useMobilePage({
    title: 'Schedules',
    subtitle: `${schedules.length} schedule${schedules.length === 1 ? '' : 's'}`,
    onRefresh: refreshFromDevice,
  });

  const items = useMemo<ScheduleListItem[]>(
    () =>
      schedules.map((row, position) => {
        const id = row.scheduleId || `SCH${position + 1}`;
        const index = scheduleIndexOf(row.scheduleId);
        const title = row.description || row.label || `Schedule ${position + 1}`;
        const bits: string[] = [];
        if (row.label && row.label !== title) bits.push(row.label);
        const holiday1 = holidayNumber(row.holiday1);
        const holiday2 = holidayNumber(row.holiday2);
        if (holiday1) bits.push(`Hol 1: AR${holiday1} ${onOffText(row.status1)}`);
        if (holiday2) bits.push(`Hol 2: AR${holiday2} ${onOffText(row.status2)}`);
        return {
          index: String(index >= 0 ? index : position),
          scheduleId: id,
          title,
          subtitle: bits.join(' · ') || 'No label',
          on: onOffText(row.outputField) === 'ON',
          manual: isAutoMode(row.autoManual) === false,
        };
      }),
    [schedules]
  );

  const toggleMode = useCallback(
    async (index: string) => {
      const numeric = Number(index);
      const row = schedules.find((item) => scheduleIndexOf(item.scheduleId) === numeric);
      if (!row) return;
      const isAuto = isAutoMode(row.autoManual) ?? true;
      const next = autoManualCode(!isAuto);
      await updateSchedule(numeric, { autoManual: Number(next) }, { autoManual: next });
    },
    [schedules, updateSchedule]
  );

  return (
    <ScheduleList
      items={items}
      loading={loading}
      error={error}
      refreshing={refreshing}
      hasDevice={Boolean(selectedDevice)}
      onReadDevice={refreshFromDevice}
      onToggleMode={toggleMode}
      onOpen={(index) => navigate(`/t3000/schedules/${index}`)}
    />
  );
};
