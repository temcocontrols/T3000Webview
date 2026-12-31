/**
 * Mobile Variables - the list half of the point flow, laid out like the mock's
 * inputs.html: search pill, filter chips, rows, one muted note.
 */

import React, { useMemo } from 'react';
import { useNavigate } from 'react-router-dom';
import { getRangeLabel } from '@t3-shared/data/rangeTables';
import { useVariablesPage } from '@t3-shared/features/variables/hooks/useVariablesPage';
import { useMobilePage } from '../../../layout/MobilePageContext';
import { PointList, type PointListItem } from '../../points/components/PointList';
import { formatValue, isManual, pointId, pointPath, pointUnit, rangeCode } from '../../points/pointKind';

export const VariablesPageMobile: React.FC = () => {
  const navigate = useNavigate();
  const {
    variables,
    loading,
    error,
    refreshing,
    selectedDevice,
    handleRefreshFromDevice,
    updateVariableField,
  } = useVariablesPage();

  useMobilePage({
    title: 'Variables',
    subtitle: `${variables.length} points`,
    onRefresh: handleRefreshFromDevice,
  });

  const items = useMemo<PointListItem[]>(
    () =>
      variables.map((variable) => {
        const index = String(variable.variableIndex ?? '');
        const analog = parseInt(String(variable.digitalAnalog ?? '0'), 10) === 1;
        const range = getRangeLabel('VARIABLE', rangeCode(variable), analog ? 1 : 0);
        const unit = pointUnit('variable', variable);
        return {
          index,
          pointId: pointId(index, 'variable'),
          title: variable.fullLabel || variable.label || `Variable ${parseInt(index || '0', 10) + 1}`,
          subtitle: `${analog ? 'Analog' : 'Digital'} · ${unit || '—'} · ${range}`,
          value: formatValue(variable.fValue),
          unit,
          manual: isManual(variable),
          analog,
        };
      }),
    [variables],
  );

  const toggleMode = async (index: string) => {
    const row = variables.find((item) => String(item.variableIndex) === index);
    if (!row) return;
    try {
      await updateVariableField(index, 'autoManual', isManual(row) ? '0' : '1', row);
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
      onOpen={(index) => navigate(pointPath('variable', index))}
    />
  );
};
