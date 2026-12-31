/**
 * Guard for the More page layout: the six groups, and the desktop page order
 * inside them (Programs → PID loops → Schedules → Holidays, Graphics first in
 * Design, …). The dock owns Home / Inputs / Outputs / Variables / Dashboard, so
 * those must not be repeated here.
 */
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { MorePageMobile } from './MorePageMobile';

let host: HTMLDivElement;

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
});

afterEach(() => {
  host.remove();
});

const render = async () => {
  await act(async () => {
    createRoot(host).render(
      <MemoryRouter initialEntries={['/t3000/more']}>
        <MorePageMobile />
      </MemoryRouter>,
    );
  });
};

const headings = () =>
  Array.from(host.querySelectorAll('.section-head h2')).map((h) => h.textContent ?? '');

const links = () => Array.from(host.querySelectorAll('a.mini')).map((a) => a.getAttribute('href') ?? '');

describe('MorePageMobile', () => {
  it('keeps the six groups in order', async () => {
    await render();
    expect(headings()).toEqual([
      'Control',
      'Monitoring',
      'Points & data',
      'Design',
      'Tooling',
      'System',
    ]);
  });

  it('lists the pages in the desktop order', async () => {
    await render();
    const to = links();
    expect(to.indexOf('/t3000/programs')).toBeLessThan(to.indexOf('/t3000/pidloops'));
    expect(to.indexOf('/t3000/pidloops')).toBeLessThan(to.indexOf('/t3000/schedules'));
    expect(to.indexOf('/t3000/schedules')).toBeLessThan(to.indexOf('/t3000/holidays'));
    // Alarms keeps the top slot of Monitoring (it carries the count pill).
    expect(to.indexOf('/t3000/alarms')).toBeLessThan(to.indexOf('/t3000/trendlogs'));
    expect(to.indexOf('/t3000/trendlogs')).toBeLessThan(to.indexOf('/t3000/trends/chart'));
    expect(to.indexOf('/t3000/trends/chart')).toBeLessThan(to.indexOf('/t3000/fdd'));
    expect(to.indexOf('/t3000/graphics')).toBeLessThan(to.indexOf('/t3000/design'));
  });

  it('carries the desktop pages it used to leave out, without the dock ones', async () => {
    await render();
    const to = links();
    expect(to).toContain('/t3000/array');
    expect(to).toContain('/t3000/database/config');
    expect(to).toContain('/t3000/develop/logs');
    expect(to).not.toContain('/t3000/dashboard');
    expect(to).not.toContain('/t3000/inputs');
    expect(to).not.toContain('/t3000/outputs');
    expect(to).not.toContain('/t3000/variables');
  });
});
