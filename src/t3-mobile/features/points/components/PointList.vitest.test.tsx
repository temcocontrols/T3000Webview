/**
 * Regression guard for the phone point list and the shared filter.
 * Rendered with react-dom/server so the test needs no extra dependency.
 */

import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { filterPoints } from '../filterPoints';
import { PointList, type PointListItem } from './PointList';
import { PointRow } from './PointRow';

const items: PointListItem[] = [
  { index: '0', pointId: 'IN1', title: 'Space Temp', subtitle: 'Analog · °C · 10K Type2', value: '22.50', unit: '°C', manual: false, analog: true },
  { index: '1', pointId: 'IN2', title: 'Return Air', subtitle: 'Analog · °C · 10K Type2', value: '31.80', unit: '°C', manual: true, analog: true },
  { index: '2', pointId: 'IN3', title: 'Filter Status', subtitle: 'Digital · — · Off/On', value: '0.00', manual: false, analog: false },
];

describe('filterPoints', () => {
  it('returns every point when there is no search and no filter', () => {
    expect(filterPoints(items, '', 'all')).toHaveLength(3);
  });

  it('filters by manual override', () => {
    expect(filterPoints(items, '', 'manual').map((p) => p.pointId)).toEqual(['IN2']);
  });

  it('separates analog from digital', () => {
    expect(filterPoints(items, '', 'analog').map((p) => p.pointId)).toEqual(['IN1', 'IN2']);
    expect(filterPoints(items, '', 'digital').map((p) => p.pointId)).toEqual(['IN3']);
  });

  it('searches label, subtitle and point id, ignoring case and padding', () => {
    expect(filterPoints(items, '  return ', 'all').map((p) => p.pointId)).toEqual(['IN2']);
    expect(filterPoints(items, 'digital', 'all').map((p) => p.pointId)).toEqual(['IN3']);
    expect(filterPoints(items, 'in1', 'all').map((p) => p.pointId)).toEqual(['IN1']);
  });

  it('combines the search with the chip', () => {
    expect(filterPoints(items, 'temp', 'manual')).toHaveLength(0);
  });
});

describe('PointRow', () => {
  it('uses the mock row: lead, title, reading with unit, switch - no chevron', () => {
    const html = renderToStaticMarkup(
      <PointRow
        pointId="IN1"
        title="Space Temp"
        subtitle="Analog · °C · 10K Type2"
        value="22.50"
        unit="°C"
        manual={false}
        onOpen={() => undefined}
        onToggleMode={() => undefined}
      />,
    );
    expect(html).toContain('class="row"');
    expect(html).toContain('class="lead id"');
    expect(html).toContain('class="text"');
    expect(html).toContain('class="reading"');
    expect(html).toContain('22.50');
    expect(html).toContain('°C');
    expect(html).toContain('aria-checked="false"');
    expect(html).not.toContain('chev');
  });

  it('marks an alarm row and a manual override', () => {
    const html = renderToStaticMarkup(
      <PointRow
        pointId="IN2"
        title="Return Air"
        subtitle="Analog · °C"
        value="31.80"
        unit="°C"
        manual
        alarm
        onOpen={() => undefined}
        onToggleMode={() => undefined}
      />,
    );
    expect(html).toContain('class="lead id bad"');
    expect(html).toContain('aria-checked="true"');
    expect(html).toContain('var(--danger)');
  });
});

describe('PointList', () => {
  it('asks for a device before rendering any row', () => {
    const html = renderToStaticMarkup(
      <PointList
        items={[]}
        loading={false}
        hasDevice={false}
        onReadDevice={() => undefined}
        onToggleMode={() => undefined}
        onOpen={() => undefined}
      />,
    );
    expect(html).toContain('No device selected');
    expect(html).not.toContain('class="row"');
  });

  it('offers the read action when the device has not been read yet', () => {
    const html = renderToStaticMarkup(
      <PointList
        items={[]}
        loading={false}
        hasDevice
        onReadDevice={() => undefined}
        onToggleMode={() => undefined}
        onOpen={() => undefined}
      />,
    );
    expect(html).toContain('No points loaded');
    expect(html).toContain('Read from device');
  });

  it('renders the mock list: search pill, four chips, one row per point, muted note', () => {
    const html = renderToStaticMarkup(
      <PointList
        items={items}
        loading={false}
        hasDevice
        onReadDevice={() => undefined}
        onToggleMode={() => undefined}
        onOpen={() => undefined}
      />,
    );
    expect(html.match(/class="row"/g)).toHaveLength(3);
    expect(html).toContain('class="search"');
    expect(html.match(/class="chip"/g)).toHaveLength(4);
    expect(html).toContain('>Analog<');
    expect(html).toContain('>Digital<');
    expect(html).toContain('>Manual<');
    expect(html).toContain('class="muted"');
    expect(html).not.toContain('t3m-');
  });
});
