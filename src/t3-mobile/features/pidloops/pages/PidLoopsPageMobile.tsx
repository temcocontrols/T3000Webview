/**
 * PidLoopsPageMobile — `/t3000/pidloops` on a phone, built like the Inputs list:
 * search pill, filter chips, one row per loop, and a muted note. Tapping a row
 * opens the loop page (`/t3000/pidloops/:index`).
 */

import React, { useCallback, useMemo } from 'react';
import { useNavigate } from 'react-router-dom';
import { usePidLoopsPage } from '@t3-shared/features/pidloops/hooks/usePidLoopsPage';
import { PID_AUTO, PID_TIME_MIN } from '@t3-react/features/pidloops/services/pidLoopService';
import { autoManualCode } from '@t3-shared/utils/autoManual';
import { useMobilePage } from '../../../layout/MobilePageContext';
import { PidLoopList, type PidLoopListItem } from '../components/PidLoopList';

export const PidLoopsPageMobile: React.FC = () => {
  const navigate = useNavigate();
  const { loops, loading, error, refreshing, selectedDevice, pointOf, refreshFromDevice, updateLoop } =
    usePidLoopsPage();

  useMobilePage({
    title: 'PID loops',
    subtitle: `${loops.length} loops`,
    onRefresh: refreshFromDevice,
  });

  const items = useMemo<PidLoopListItem[]>(
    () =>
      loops.map((row) => {
        const { input, setpoint } = pointOf(row);
        const target = setpoint.name || 'no setpoint';
        const time = row.timeType === PID_TIME_MIN ? 'min' : 'hour';
        return {
          index: String(row.index),
          slot: `PID ${row.index + 1}`,
          title: input.name || 'No input',
          subtitle: `Setpoint ${target} · P ${row.proportional} · I ${row.integral} · ${time}`,
          output: `${(row.outputValue / 1000).toFixed(1)}%`,
          manual: row.autoManual !== PID_AUTO,
        };
      }),
    [loops, pointOf]
  );

  const toggleMode = useCallback(
    async (index: string) => {
      const numeric = Number(index);
      const row = loops.find((item) => item.index === numeric);
      if (!row) return;
      const next = autoManualCode(row.autoManual !== PID_AUTO);
      await updateLoop(
        row,
        { auto_manual: Number(next) },
        { autoManual: Number(next) }
      );
    },
    [loops, updateLoop]
  );

  return (
    <PidLoopList
      items={items}
      loading={loading}
      error={error}
      refreshing={refreshing}
      hasDevice={Boolean(selectedDevice)}
      onReadDevice={refreshFromDevice}
      onToggleMode={toggleMode}
      onOpen={(index) => navigate(`/t3000/pidloops/${index}`)}
    />
  );
};
