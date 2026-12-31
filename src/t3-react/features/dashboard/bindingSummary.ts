/**
 * Wording of the dashboard's live device information — the Device state counts,
 * the Binding diagnostics and the selected channel's details.
 *
 * The desktop hero draws these beside the faceplate and the phone page stacks
 * them below it; both render the rows produced here so the two never drift.
 */
import type { DeviceFaceplateBinding } from '@t3-react/shared/hooks/useDeviceFaceplate';
import type { ChannelState } from '@t3-react/shared/services/faceplateBinding';
import {
  formatChannelMode,
  formatChannelValue,
  formatHoaPosition,
} from '@t3-react/shared/services/faceplateBinding';

export interface InfoRowData {
  label: string;
  value: string;
  /** Long hover text (desktop only — the phone has no hover). */
  hint?: string;
}

export const KIND_LABEL: Record<ChannelState['kind'], string> = {
  UI: 'Universal input',
  DO: 'Digital output',
  AO: 'Analog output',
};

export function formatTime(date: Date | null): string {
  if (!date) return '—';
  return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
}

/** Every non-empty field of the bound point row, as `key=value · …`. */
export function describeRowFields(state: ChannelState): string {
  const row = state.row;
  if (!row) return '';
  return Object.entries(row)
    .filter(([, value]) => value !== undefined && value !== null && String(value).trim() !== '')
    .map(([key, value]) => `${key}=${String(value)}`)
    .join(' · ');
}

/** How many lamps are lit / how many outputs are on, for the Device state rows. */
export function deviceStateCounts(binding: DeviceFaceplateBinding) {
  const stateList = Object.values(binding.states);
  return {
    stateList,
    outputsOnList: stateList.filter((state) => state.kind === 'DO' && state.on),
    alarmLampCount: stateList.filter((state) => state.alarm).length,
    inputsOnCount: stateList.filter((state) => state.kind === 'UI' && state.on).length,
  };
}

/** The six Binding diagnostics rows: what was read, what matched, and why. */
export function bindingDiagnosticRows(
  binding: DeviceFaceplateBinding,
  online: boolean,
  serialNumber: number | null
): InfoRowData[] {
  const diag = binding.diagnostics;

  const type =
    diag.miniType != null
      ? `mini_type ${diag.miniType} (${diag.miniTypeName})${diag.fw ? ` · fw ${diag.fw}` : ''}`
      : `settings ${diag.settingsTried ? 'failed' : 'not read'} · class ${
          diag.productClassLabel ?? '—'
        } · name "${diag.productName ?? '—'}"`;
  const model = diag.isFallback
    ? `unresolved → default T3-BB · ${diag.inCount} UI / ${diag.doCount} DO / ${diag.aoCount} AO`
    : `${diag.modelLabel} · ${diag.inCount} UI / ${diag.doCount} DO / ${diag.aoCount} AO`;
  const points = `IN ${diag.inputRows} rows${diag.inputRange ? ` (${diag.inputRange})` : ''} · OUT ${
    diag.outputRows
  } rows${diag.outputRange ? ` (${diag.outputRange})` : ''} · matched ${diag.channelsMatched}/${
    diag.channelsTotal
  }`;
  const read = `${online ? '' : 'offline · '}${formatTime(diag.lastUpdated)}${
    diag.syncing ? ' · reading…' : ''
  }${diag.loading ? ' · loading…' : ''}${diag.error ? ` · ${diag.error}` : ''}`;

  const typeTitle = [
    `device: SN ${serialNumber ?? '—'} · productName "${diag.productName ?? '—'}"`,
    `productClassId: ${diag.productClassLabel ?? '—'}${
      diag.productClassNote ? ` (${diag.productClassNote})` : ''
    }`,
    `nameShowOnTree: "${diag.nameShowOnTree ?? '—'}" · showLabelName: "${diag.showLabelName ?? '—'}"`,
    `settings read: panel ${diag.settingsTarget.panelId ?? '—'} · object ${
      diag.settingsTarget.objectInstance ?? '—'
    } → ${
      diag.settingsOk
        ? 'ok (400 bytes)'
        : diag.settingsTried
          ? `error: ${diag.settingsError ?? 'unknown'}`
          : 'not attempted'
    }`,
    diag.settingsOk ? `mini_type ${diag.miniType} = ${diag.miniTypeName} · fw ${diag.fw}` : '',
  ]
    .filter(Boolean)
    .join('\n');
  const modelTitle = `rule: ${diag.rule}\n${diag.detail}\ncounts: ${diag.inCount} UI / ${diag.doCount} DO / ${diag.aoCount} AO${
    diag.isFallback ? '\n(default T3-BB layout — the device type was not resolved)' : ''
  }`;
  const mapTitle = `UI n → input row n-1 · DO n → output row n-1 · A(do+n) → output row do+n-1\n${diag.channelMapSummary}`;
  const pointsTitle = `input-points rows: ${diag.inputRows}${
    diag.inputRange ? ` (index ${diag.inputRange})` : ''
  }\noutput-points rows: ${diag.outputRows}${
    diag.outputRange ? ` (index ${diag.outputRange})` : ''
  }\nchannels with a point row: ${diag.channelsMatched}/${diag.channelsTotal}\n"—" = no reading / no point row`;
  const whyTitle = `${diag.detail}\nrule: ${diag.rule}${diag.isFallback ? ' (fallback counts)' : ''}`;
  const readTitle = `last update: ${formatTime(diag.lastUpdated)}\n${
    online ? 'online' : 'offline'
  }${diag.loading ? ' · loading' : ''}${diag.syncing ? ' · reading from device' : ''}${
    diag.error ? `\nerror: ${diag.error}` : ''
  }`;

  return [
    { label: 'Type', value: type, hint: typeTitle },
    { label: 'Model', value: model, hint: modelTitle },
    { label: 'Map', value: diag.channelMapSummary || '—', hint: mapTitle },
    { label: 'Points', value: points, hint: pointsTitle },
    { label: 'Why', value: diag.detail, hint: whyTitle },
    { label: 'Read', value: read, hint: readTitle },
  ];
}

/** The selected channel's details (the desktop info card / the phone channel card). */
export function channelInfoRows(selected: ChannelState): InfoRowData[] {
  const raw = selected.rawValue != null ? `raw ${selected.rawValue}` : '';
  // `formatChannelValue` already appends the units for analog channels; on digital
  // channels the units column holds a numeric code, so it is not shown.
  const valueLine = [formatChannelValue(selected), raw].filter(Boolean).join(' · ');
  const rowDump = describeRowFields(selected);

  return [
    {
      label: 'Name',
      value: selected.fullLabel
        ? selected.shortLabel && selected.shortLabel !== selected.fullLabel
          ? `${selected.fullLabel} (${selected.shortLabel})`
          : selected.fullLabel
        : selected.shortLabel || '—',
    },
    {
      label: 'Point',
      value: [
        `${selected.pointType} row ${selected.index}`,
        selected.id,
        selected.row?.inputId || selected.row?.outputId || '',
      ]
        .filter(Boolean)
        .join(' · '),
    },
    { label: 'Value', value: valueLine },
    {
      label: 'Signal',
      value: [
        selected.digitalAnalog === 0 ? 'Digital' : 'Analog',
        selected.rangeLabel || '',
        (selected.row?.rangeField ?? selected.row?.range) != null
          ? `range ${selected.row?.rangeField ?? selected.row?.range}`
          : '',
      ]
        .filter(Boolean)
        .join(' · '),
    },
    {
      label: 'Lamp',
      value: selected.alarm
        ? `fault — ${selected.faultText ?? 'status'}`
        : selected.on
          ? 'lit'
          : 'off',
    },
    {
      label: 'Mode',
      value:
        selected.kind === 'DO'
          ? formatChannelMode(selected.mode)
          : selected.mode === 'manual'
            ? 'Manual'
            : 'Auto',
    },
    ...(selected.kind === 'DO'
      ? [{ label: 'HOA switch', value: `${formatHoaPosition(selected.hwSwitch)} (physical)` }]
      : []),
    {
      label: 'Write',
      value: selected.writable
        ? 'writable — click the rocker to toggle'
        : `read-only${selected.readOnlyReason ? ` — ${selected.readOnlyReason}` : ''}`,
    },
    rowDump
      ? { label: 'Row', value: rowDump, hint: rowDump }
      : { label: 'Row', value: 'no point row cached for this channel' },
  ];
}
