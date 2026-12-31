/**
 * ProgramsPageMobile — `/t3000/programs` on a phone, built like the Inputs list:
 * search pill, filter chips, one row per program, and a muted note. Tapping a
 * row opens the program page (`/t3000/programs/:index`).
 */

import React, { useCallback, useMemo } from 'react';
import { useNavigate } from 'react-router-dom';
import { useProgramsPage } from '@t3-shared/features/programs/hooks/useProgramsPage';
import {
  executionTimeText,
  programIndexOf,
  programIsOn,
} from '@t3-shared/features/programs/services/programApi';
import { autoManualCode, isAutoMode } from '@t3-shared/utils/autoManual';
import { useMobilePage } from '../../../layout/MobilePageContext';
import { ProgramList, type ProgramListItem } from '../components/ProgramList';

export const ProgramsPageMobile: React.FC = () => {
  const navigate = useNavigate();
  const {
    programs,
    loading,
    error,
    refreshing,
    selectedDevice,
    refreshFromDevice,
    updateProgram,
  } = useProgramsPage();

  useMobilePage({
    title: 'Programs',
    subtitle: `${programs.length} program${programs.length === 1 ? '' : 's'}`,
    onRefresh: refreshFromDevice,
  });

  const items = useMemo<ProgramListItem[]>(
    () =>
      programs.map((row, position) => {
        const id = row.programId || `PRG${position + 1}`;
        const index = programIndexOf(row.programId);
        const runTime = executionTimeText(row.programPointer);
        const bits = [
          row.programSize ? `${row.programSize} B` : '',
          runTime,
          row.programList || '',
        ].filter(Boolean);
        return {
          index: String(index >= 0 ? index : position),
          programId: id,
          title: row.programLabel || row.programList || `Program ${position + 1}`,
          subtitle: bits.join(' · ') || 'No label',
          on: programIsOn(row.programStatus),
          manual: isAutoMode(row.autoManual) === false,
        };
      }),
    [programs]
  );

  const toggleMode = useCallback(
    async (index: string) => {
      const numeric = Number(index);
      const row = programs.find((item) => programIndexOf(item.programId) === numeric);
      if (!row) return;
      const isAuto = isAutoMode(row.autoManual) ?? true;
      const next = autoManualCode(!isAuto);
      await updateProgram(numeric, { autoManual: Number(next) }, { autoManual: next });
    },
    [programs, updateProgram]
  );

  return (
    <ProgramList
      items={items}
      loading={loading}
      error={error}
      refreshing={refreshing}
      hasDevice={Boolean(selectedDevice)}
      onReadDevice={refreshFromDevice}
      onToggleMode={toggleMode}
      onOpen={(index) => navigate(`/t3000/programs/${index}`)}
    />
  );
};
