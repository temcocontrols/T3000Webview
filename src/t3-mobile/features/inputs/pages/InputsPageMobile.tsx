/**
 * Mobile Inputs - the list half of the point flow, laid out like the mock's
 * inputs.html: search pill, filter chips, rows, one muted note.
 */

import React, { useMemo } from 'react';
import { useNavigate } from 'react-router-dom';
import { getRangeLabel } from '@t3-shared/data/rangeTables';
import { useInputsPage } from '@t3-shared/features/inputs/hooks/useInputsPage';
import { useMobilePage } from '../../../layout/MobilePageContext';
import { PointList, type PointListItem } from '../../points/components/PointList';
import { formatValue, isManual, pointId, pointPath, pointUnit, rangeCode } from '../../points/pointKind';

export const InputsPageMobile: React.FC = () => {
  const navigate = useNavigate();
  const {
    inputs,
    loading,
    error,
    refreshing,
    selectedDevice,
    handleRefreshFromDevice,
    updateInputField,
  } = useInputsPage();

  useMobilePage({
    title: 'Inputs',
    subtitle: `${inputs.length} points`,
    onRefresh: handleRefreshFromDevice,
  });

  const items = useMemo<PointListItem[]>(
    () =>
      inputs.map((input) => {
        const index = String(input.inputIndex ?? '');
        const analog = parseInt(String(input.digitalAnalog ?? '0'), 10) === 1;
        const range = getRangeLabel('INPUT', rangeCode(input), analog ? 1 : 0);
        const unit = pointUnit('input', input);
        return {
          index,
          pointId: pointId(index, 'input'),
          title: input.fullLabel || input.label || `Input ${parseInt(index || '0', 10) + 1}`,
          subtitle: `${analog ? 'Analog' : 'Digital'} · ${unit || '—'} · ${range}`,
          value: formatValue(input.fValue),
          unit,
          manual: isManual(input),
          analog,
        };
      }),
    [inputs],
  );

  const toggleMode = async (index: string) => {
    const row = inputs.find((item) => String(item.inputIndex) === index);
    if (!row) return;
    try {
      await updateInputField(index, 'autoManual', isManual(row) ? '0' : '1', row);
    } catch {
      /* the row keeps its previous state */
    }
  };

  return (
    <PointList
      items={items}
      loading={loading}
      error={error}
      refreshing={refreshing}
      hasDevice={Boolean(selectedDevice)}
      onReadDevice={handleRefreshFromDevice}
      onToggleMode={toggleMode}
      onOpen={(index) => navigate(pointPath('input', index))}
    />
  );
};
