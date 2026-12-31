/**
 * Mobile Outputs - the list half of the point flow, laid out like the mock's
 * inputs.html: search pill, filter chips, rows, one muted note.
 */

import React, { useMemo } from 'react';
import { useNavigate } from 'react-router-dom';
import { getRangeLabel } from '@t3-shared/data/rangeTables';
import { useOutputsPage } from '@t3-shared/features/outputs/hooks/useOutputsPage';
import { useMobilePage } from '../../../layout/MobilePageContext';
import { PointList, type PointListItem } from '../../points/components/PointList';
import { formatValue, isManual, pointId, pointPath, pointUnit, rangeCode } from '../../points/pointKind';

export const OutputsPageMobile: React.FC = () => {
  const navigate = useNavigate();
  const {
    outputs,
    loading,
    error,
    refreshing,
    selectedDevice,
    handleRefreshFromDevice,
    updateOutputField,
  } = useOutputsPage();

  useMobilePage({
    title: 'Outputs',
    subtitle: `${outputs.length} points`,
    onRefresh: handleRefreshFromDevice,
  });

  const items = useMemo<PointListItem[]>(
    () =>
      outputs.map((output) => {
        const index = String(output.outputIndex ?? '');
        const analog = parseInt(String(output.digitalAnalog ?? '0'), 10) === 1;
        const range = getRangeLabel('OUTPUT', rangeCode(output), analog ? 1 : 0);
        const unit = pointUnit('output', output);
        return {
          index,
          pointId: pointId(index, 'output'),
          title: output.fullLabel || output.label || `Output ${parseInt(index || '0', 10) + 1}`,
          subtitle: `${analog ? 'Analog' : 'Digital'} · ${unit || '—'} · ${range}`,
          value: formatValue(output.fValue),
          unit,
          manual: isManual(output),
          analog,
        };
      }),
    [outputs],
  );

  const toggleMode = async (index: string) => {
    const row = outputs.find((item) => String(item.outputIndex) === index);
    if (!row) return;
    try {
      await updateOutputField(index, 'autoManual', isManual(row) ? '0' : '1', row);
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
      onOpen={(index) => navigate(pointPath('output', index))}
    />
  );
};
