/**
 * App branding — the running build's own name instead of the shipped "T3000".
 *
 * Mirrors `api/tests/app_config.rs`: prose is swapped, identifiers are not, and with no
 * config (host never answered) every helper returns the text unchanged.
 */

import { describe, it, expect } from 'vitest';
import { brandFromConfig, brandProse, brandText } from '../../../src/t3-react/shared/brand';
import { brandMarkdown } from '../../../src/t3-react/features/documentation/utils/docBranding';
import { appBrand, brand, setAppBrand } from '../../../src/t3-vue/brand';

const CONFIG = {
  AppTitleString: 'T1111 Building Automation System',
  AppOutputName: 'T1111',
  AppExeOutputName: 'T1111.exe',
};

describe('brandFromConfig', () => {
  it('is null when the host sent nothing', () => {
    expect(brandFromConfig(undefined)).toBeNull();
    expect(brandFromConfig({})).toBeNull();
    expect(brandFromConfig({ AppTitleString: '   ' })).toBeNull();
  });

  it('falls back to AppOutputString when AppOutputName is empty', () => {
    expect(brandFromConfig({ AppOutputString: 'T1111' })).toEqual({ title: '', name: 'T1111', exe: '' });
  });
});

describe('brandProse', () => {
  const cfg = { ...CONFIG, AppTitleString: CONFIG.AppTitleString };
  const b = brandFromConfig(cfg)!;

  it('brands the title string, the exe and the product word', () => {
    expect(brandProse('Welcome to T3000 Building Automation System', b))
      .toBe('Welcome to T1111 Building Automation System');
    expect(brandProse('Open T3000.exe and run T3000', b)).toBe('Open T1111.exe and run T1111');
  });

  it('leaves identifiers alone', () => {
    const text = 'T3000.db, T3000_DEVICES, T3000-x, /api/t3000, t3000_web';
    expect(brandProse(text, b)).toBe(text);
  });

  it('rewrites heading anchors with the new slug', () => {
    expect(brandProse('## T3000 Overview\n\n[jump](#t3000-overview)', b))
      .toBe('## T1111 Overview\n\n[jump](#t1111-overview)');
  });
});

describe('brandText', () => {
  it('returns the text unchanged with no brand (fallback = T3000)', () => {
    expect(brandText('T3000 Logs', null)).toBe('T3000 Logs');
    expect(brandText('', brandFromConfig(CONFIG))).toBe('');
  });

  it('brands a plain label when the host answered', () => {
    expect(brandText('T3000 Logs', brandFromConfig(CONFIG))).toBe('T1111 Logs');
  });
});

describe('brandMarkdown', () => {
  it('skips fenced code and only renames the exe inside inline code', () => {
    const b = brandFromConfig(CONFIG);
    const md = 'Use T3000 here.\n\n```\nT3000.exe / T3000\n```\n\nRun `T3000.exe` or `T3000_DEVICES`.\n';
    const out = brandMarkdown(md, b);
    expect(out).toContain('Use T1111 here.');
    expect(out).toContain('```\nT3000.exe / T3000\n```');
    expect(out).toContain('Run `T1111.exe` or `T3000_DEVICES`.');
  });

  it('returns markdown untouched with no brand', () => {
    expect(brandMarkdown('# T3000', null)).toBe('# T3000');
  });
});

describe('Vue template helper', () => {
  it('paints T3000 until the host answers, then the build name', () => {
    setAppBrand(undefined);
    expect(appBrand.value).toBeNull();
    expect(brand('T3000 Hvac')).toBe('T3000 Hvac');

    setAppBrand(CONFIG);
    expect(brand('T3000 Hvac')).toBe('T1111 Hvac');

    setAppBrand(undefined);
  });
});
