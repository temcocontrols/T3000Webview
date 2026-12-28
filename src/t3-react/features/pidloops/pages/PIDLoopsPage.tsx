import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  DataGrid,
  DataGridBody,
  DataGridRow,
  DataGridHeader,
  DataGridHeaderCell,
  DataGridCell,
  TableCellLayout,
  TableColumnDefinition,
  createTableColumn,
  Switch,
  Spinner,
  Text,
  Tooltip,
} from '@fluentui/react-components';
import {
  ArrowClockwiseRegular,
  SearchRegular,
  ErrorCircleRegular,
  InfoRegular,
} from '@fluentui/react-icons';
import { useDeviceTreeStore } from '../../devices/store/deviceTreeStore';
import { API_BASE_URL } from '@t3-react/config/constants';
import { PanelDataRefreshService } from '@t3-react/shared/services/panelDataRefreshService';
import { useRegisterCsvHandlers } from '@t3-react/shared/context/CsvOperationsContext';
import { exportToCsv } from '@t3-react/shared/utils/csvUtils';
import {
  INPUT_ANALOG_RANGES,
  VARIABLE_ANALOG_RANGES,
  type RangeOption,
} from '@t3-shared/data/rangeTables';
import LogUtil from '@hvac/Util/LogUtil';
import { usePageRefresh } from '@t3-react/shared/hooks/usePageRefresh';
import { useBrandText } from '@t3-react/shared/hooks/useBrandText';
import styles from './PIDLoopsPage.module.css';
import {
  PID_AUTO,
  PID_LOOP_COUNT,
  PID_MANUAL,
  PID_POINT_INPUT,
  PID_POINT_NONE,
  PID_POINT_OUTPUT,
  PID_POINT_VARIABLE,
  PID_TIME_HOUR,
  PID_TIME_MIN,
  emptyPidLoops,
  toPidLoop,
  writePidLoop,
  writePointValue,
  type PidLoop,
  type PidLoopPatch,
} from '../services/pidLoopService';

/* --------------------------------------------------------------------------------------
 * Display rules — taken from the desktop controller grid (BacnetController.cpp):
 *   NUM = row + 1; Value = input_value / 1000 ("%.1f"); Output = value / 1000 ("%.1f%%");
 *   A/M = Auto / Manual; Action = "-" or "+"; Der = rate / 100 ("%.2f"); Bias <= 100;
 *   Time = Hour / Min; Input / Setpoint = the referenced point's label, or "panel-IN3".
 * ------------------------------------------------------------------------------------ */

interface PointInfo {
  label: string;
  range: number;
  digitalAnalog: string;
  /** Live value in device units (×1000) — what the Value column shows once the point is picked. */
  value: number;
  /** The record as the API returned it, needed to write the point back. */
  raw: Record<string, any>;
}

interface PointBook {
  inputs: Map<number, PointInfo>;
  variables: Map<number, PointInfo>;
}

interface PointRef {
  name: string;
  units: string;
}

function unitText(table: RangeOption[], value: number): string {
  const option = table.find(entry => entry.value === value);
  const text = option?.unit ?? option?.label ?? '';
  if (text === 'Deg.C') return '\u00b0C';
  if (text === 'Deg.F') return '\u00b0F';
  return text;
}

function describePoint(book: PointBook, panel: number, type: number, number: number): PointRef {
  if (type === PID_POINT_INPUT) {
    const point = book.inputs.get(number);
    const label = (point?.label ?? '').trim();
    return {
      name: label !== '' ? label : `${panel}-IN${number + 1}`,
      units: point && point.digitalAnalog === '1' ? unitText(INPUT_ANALOG_RANGES, point.range) : '',
    };
  }
  if (type === PID_POINT_VARIABLE) {
    const point = book.variables.get(number);
    const label = (point?.label ?? '').trim();
    return {
      name: label !== '' ? label : `${panel}-VAR${number + 1}`,
      units: point && point.digitalAnalog === '1' ? unitText(VARIABLE_ANALOG_RANGES, point.range) : '',
    };
  }
  if (type === PID_POINT_OUTPUT) {
    return { name: `${panel}-OUT${number + 1}`, units: '' };
  }
  return { name: '', units: '' };
}

/**
 * Turn what the user typed in the Input column into a point reference.
 *
 * The desktop reads that text with ispoint() (BacNetProgram_transplant.cpp): an optional
 * "net." / "panel-" prefix, then IN<n> or VAR<n> (1-based), otherwise a point label.
 * Empty text clears the reference, like the desktop does.
 */
function resolvePointText(
  text: string,
  panel: number,
  book: PointBook
): { type: number; panel: number; number: number } | null {
  const typed = text.trim().toUpperCase();
  if (typed === '') return { type: PID_POINT_NONE, panel: 0, number: 0 };

  let rest = typed;
  const dot = rest.indexOf('.');
  if (dot >= 0) rest = rest.slice(dot + 1);
  const dash = rest.indexOf('-');
  if (dash >= 0) rest = rest.slice(dash + 1);
  rest = rest.replace(/\s+/g, '');

  const match = /^(IN|VAR)(\d+)$/.exec(rest);
  if (match) {
    const number = Number(match[2]) - 1;
    const type = match[1] === 'IN' ? PID_POINT_INPUT : PID_POINT_VARIABLE;
    const known = type === PID_POINT_INPUT ? book.inputs.has(number) : book.variables.has(number);
    return known ? { type, panel, number } : null;
  }

  for (const [number, point] of book.inputs) {
    if (point.label.trim().toUpperCase() === typed) {
      return { type: PID_POINT_INPUT, panel, number };
    }
  }
  for (const [number, point] of book.variables) {
    if (point.label.trim().toUpperCase() === typed) {
      return { type: PID_POINT_VARIABLE, panel, number };
    }
  }
  return null;
}

/** Editable numeric cells: what the page shows, what the device stores, and the range. */
type NumericField = 'inputValue' | 'outputValue' | 'proportional' | 'integral' | 'differential' | 'bias';

interface NumericSpec {
  label: string;
  patch: 'output_value' | 'proportional' | 'integral' | 'differential' | 'bias';
  local: NumericField;
  min: number;
  max: number;
  /** typed value × scale = device value (Output ×1000, Der ×100). */
  scale: number;
  places: number;
  suffix: string;
}

const OUTPUT_SPEC: NumericSpec = { label: 'Output', patch: 'output_value', local: 'outputValue', min: 0, max: 100, scale: 1000, places: 1, suffix: '%' };
/** Value column: shown as %.1f; the write goes to the referenced point, so only scale/format are used. */
const INPUT_VALUE_SPEC: NumericSpec = { label: 'Value', patch: 'input_value', local: 'inputValue', min: -100000, max: 100000, scale: 1000, places: 1, suffix: '' };
const PROPORTIONAL_SPEC: NumericSpec = { label: 'Proportional', patch: 'proportional', local: 'proportional', min: 0, max: 255, scale: 1, places: 0, suffix: '' };
const INTEGRAL_SPEC: NumericSpec = { label: 'Integral', patch: 'integral', local: 'integral', min: 0, max: 255, scale: 1, places: 0, suffix: '' };
const DERIVATIVE_SPEC: NumericSpec = { label: 'Derivative', patch: 'differential', local: 'differential', min: 0, max: 2, scale: 100, places: 2, suffix: '' };
const BIAS_SPEC: NumericSpec = { label: 'Bias', patch: 'bias', local: 'bias', min: 0, max: 100, scale: 1, places: 0, suffix: '' };

/**
 * One editable number in the grid. It keeps its own text so a keystroke never re-renders the
 * whole column set (which would drop focus mid-edit); the value is written to the device when
 * the cell is left, or on Enter. Escape puts the device value back.
 */
const PidNumericCell: React.FC<{
  value: number;
  spec: NumericSpec;
  disabled: boolean;
  busy: boolean;
  onCommit: (text: string) => void;
}> = ({ value, spec, disabled, busy, onCommit }) => {
  const shown = `${(value / spec.scale).toFixed(spec.places)}${spec.suffix}`;
  const [text, setText] = useState(shown);
  const [editing, setEditing] = useState(false);

  // Follow the device value whenever the cell is not being typed in.
  useEffect(() => {
    if (!editing) setText(shown);
  }, [shown, editing]);

  return (
    <input
      className={styles.editInput}
      value={text}
      disabled={disabled || busy}
      onFocus={() => setEditing(true)}
      onChange={event => setText(event.target.value)}
      onBlur={event => {
        setEditing(false);
        onCommit(event.target.value);
      }}
      onKeyDown={event => {
        if (event.key === 'Enter') (event.target as HTMLInputElement).blur();
        if (event.key === 'Escape') {
          setText(shown);
          (event.target as HTMLInputElement).blur();
        }
      }}
    />
  );
};

/**
 * One editable text cell (the Input column). Same editing contract as PidNumericCell:
 * commit on blur / Enter, Escape restores.
 */
const PidTextCell: React.FC<{
  value: string;
  busy: boolean;
  placeholder?: string;
  onCommit: (text: string) => void;
}> = ({ value, busy, placeholder, onCommit }) => {
  const [text, setText] = useState(value);
  const [editing, setEditing] = useState(false);

  useEffect(() => {
    if (!editing) setText(value);
  }, [value, editing]);

  return (
    <input
      className={styles.editInput}
      value={text}
      placeholder={placeholder}
      disabled={busy}
      onFocus={() => setEditing(true)}
      onChange={event => setText(event.target.value)}
      onBlur={event => {
        setEditing(false);
        onCommit(event.target.value);
      }}
      onKeyDown={event => {
        if (event.key === 'Enter') (event.target as HTMLInputElement).blur();
        if (event.key === 'Escape') {
          setText(value);
          (event.target as HTMLInputElement).blur();
        }
      }}
    />
  );
};

const PIDLoopsPage: React.FC = () => {
  const { selectedDevice, selectDevice, getFilteredDevices } = useDeviceTreeStore();
  // The running build may not be called T3000 (AppConfig.props → control message 23).
  const brand = useBrandText();

  const [loops, setLoops] = useState<PidLoop[]>(() => emptyPidLoops());
  const [book, setBook] = useState<PointBook>({ inputs: new Map(), variables: new Map() });
  const [isLoading, setIsLoading] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState('');
  const [busyKey, setBusyKey] = useState<string | null>(null);

  const panelIdOf = useCallback((device: typeof selectedDevice): number => {
    if (!device) return 0;
    return device.panelNumber ?? device.panelId ?? 0;
  }, []);

  // Auto-select first device on page load if no device is selected
  useEffect(() => {
    if (!selectedDevice) {
      const devices = getFilteredDevices();
      if (devices.length > 0) {
        selectDevice(devices[0]);
      }
    }
  }, [selectedDevice, getFilteredDevices, selectDevice]);

  // Labels + ranges of this device's inputs and variables, so Input / Setpoint can print the
  // point name the way the desktop grid does.
  const loadPoints = useCallback(async (serialNumber: number) => {
    try {
      const [inputRes, variableRes] = await Promise.all([
        fetch(`${API_BASE_URL}/api/t3_device/devices/${serialNumber}/input-points`),
        fetch(`${API_BASE_URL}/api/t3_device/devices/${serialNumber}/variable-points`),
      ]);
      const inputJson = inputRes.ok ? await inputRes.json() : { input_points: [] };
      const variableJson = variableRes.ok ? await variableRes.json() : { variable_points: [] };
      setBook({
        inputs: new Map<number, PointInfo>(
          (inputJson.input_points ?? []).map((point: any) => [
            Number(point.inputIndex),
            {
              label: point.label ?? '',
              range: Number(point.rangeField ?? 0),
              digitalAnalog: String(point.digitalAnalog ?? '0'),
              value: Number(point.fValue ?? 0),
              raw: point,
            },
          ])
        ),
        variables: new Map<number, PointInfo>(
          (variableJson.variable_points ?? []).map((point: any) => [
            Number(point.variableIndex),
            {
              label: point.label ?? '',
              range: Number(point.rangeField ?? 0),
              digitalAnalog: String(point.digitalAnalog ?? '0'),
              value: Number(point.fValue ?? 0),
              raw: point,
            },
          ])
        ),
      });
    } catch (err) {
      LogUtil.Warn('[PIDLoopsPage] Could not load point labels:', err);
      setBook({ inputs: new Map(), variables: new Map() });
    }
  }, []);

  // Read all 16 loop slots from the device (Action 17, entryType BAC_PID); the call also
  // mirrors them into the database.
  const loadFromDevice = useCallback(async (serialNumber: number, panelId?: number, objectInstance?: number) => {
    setIsLoading(true);
    setError(null);
    try {
      const result = await PanelDataRefreshService.refreshFromDevice({
        serialNumber,
        type: 'pidloop',
        panelId,
        objectInstance,
        endIndex: PID_LOOP_COUNT - 1,
      });

      const rows = emptyPidLoops();
      (result.items ?? []).forEach((raw, position) => {
        const loop = toPidLoop(raw, position);
        if (loop.index >= 0 && loop.index < PID_LOOP_COUNT) {
          rows[loop.index] = loop;
        }
      });
      setLoops(rows);
    } catch (err) {
      const message = err instanceof Error ? err.message : 'Failed to load PID loops';
      LogUtil.Error('[PIDLoopsPage] Load failed:', err);
      setError(message);
      setLoops(emptyPidLoops());
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    if (!selectedDevice) return;
    const serial = selectedDevice.serialNumber;
    loadPoints(serial);
    loadFromDevice(serial, panelIdOf(selectedDevice), selectedDevice.objectInstance);
  }, [selectedDevice?.serialNumber]);

  const handleRefreshFromDevice = useCallback(async () => {
    if (!selectedDevice) return;
    setRefreshing(true);
    try {
      await loadPoints(selectedDevice.serialNumber);
      await loadFromDevice(selectedDevice.serialNumber, panelIdOf(selectedDevice), selectedDevice.objectInstance);
    } finally {
      setRefreshing(false);
    }
  }, [selectedDevice, panelIdOf, loadPoints, loadFromDevice]);

  usePageRefresh(handleRefreshFromDevice);

  // One field, one write (Action 16, entryType BAC_PID). The C++ patches the field onto the
  // controller record it holds and writes the whole record, like the desktop grid does.
  const commit = useCallback(
    async (row: PidLoop, patch: PidLoopPatch, local: Partial<PidLoop>, busy: string) => {
      if (!selectedDevice) return;
      setBusyKey(busy);
      setError(null);
      try {
        await writePidLoop(selectedDevice.serialNumber, panelIdOf(selectedDevice), row.index, patch);
        setLoops(prev => prev.map(item => (item.index === row.index ? { ...item, ...local } : item)));
      } catch (err) {
        setError(err instanceof Error ? err.message : 'The write failed.');
      } finally {
        setBusyKey(null);
      }
    },
    [selectedDevice, panelIdOf]
  );

  const commitNumeric = useCallback(
    async (row: PidLoop, spec: NumericSpec, text: string) => {
      const parsed = Number(String(text).replace(/[^0-9.+\-]/g, ''));
      if (!Number.isFinite(parsed)) {
        setError(`Please enter a number for ${spec.label}.`);
        return;
      }
      if (parsed < spec.min || parsed > spec.max) {
        setError(`${spec.label} must be between ${spec.min} and ${spec.max}.`);
        return;
      }
      const next = Math.round(parsed * spec.scale);
      if (next === row[spec.local]) return;
      await commit(row, { [spec.patch]: next } as PidLoopPatch, { [spec.local]: next }, `${row.index}.${spec.local}`);
    },
    [commit]
  );

  /**
   * The Input column: "IN3", "VAR2", "1-IN3" or a point label points the loop at that point and
   * takes its value, the way the desktop's ispoint() edit does. Empty text clears the reference.
   */
  const commitInput = useCallback(
    async (row: PidLoop, text: string) => {
      const resolved = resolvePointText(text, panelIdOf(selectedDevice), book);
      if (resolved === null) {
        setError(`"${text.trim()}" is not a point. Use IN3, VAR2 or a point label.`);
        return;
      }
      const point =
        resolved.type === PID_POINT_INPUT
          ? book.inputs.get(resolved.number)
          : resolved.type === PID_POINT_VARIABLE
            ? book.variables.get(resolved.number)
            : undefined;
      const value = point?.value ?? 0;
      const unchanged =
        row.inputPanel === resolved.panel &&
        row.inputType === resolved.type &&
        row.inputNumber === resolved.number &&
        row.inputValue === value;
      if (unchanged) return;

      await commit(
        row,
        {
          input_panel: resolved.panel,
          input_type: resolved.type,
          input_number: resolved.number,
          input_value: value,
        },
        {
          inputPanel: resolved.panel,
          inputType: resolved.type,
          inputNumber: resolved.number,
          inputValue: value,
        },
        `${row.index}.input`
      );
    },
    [book, commit, panelIdOf, selectedDevice]
  );

  /**
   * The Value column: writes the value of the point the loop reads (BAC_IN / BAC_VAR — what the
   * desktop does for CONTROLLER_INPUTVALUE), then pins the loop's own input_value to it.
   */
  const commitValue = useCallback(
    async (row: PidLoop, text: string) => {
      if (!selectedDevice) return;
      const parsed = Number(String(text).replace(/[^0-9.+\-]/g, ''));
      if (!Number.isFinite(parsed)) {
        setError('Please enter a number for Value.');
        return;
      }
      const next = Math.round(parsed * 1000);
      if (next === row.inputValue) return;
      if (row.inputType !== PID_POINT_INPUT && row.inputType !== PID_POINT_VARIABLE) {
        setError('Choose an input or variable in the Input column first.');
        return;
      }
      const isInput = row.inputType === PID_POINT_INPUT;
      const point = isInput ? book.inputs.get(row.inputNumber) : book.variables.get(row.inputNumber);
      if (!point) {
        setError('The referenced point is not loaded for this device.');
        return;
      }

      const busy = `${row.index}.value`;
      setBusyKey(busy);
      setError(null);
      try {
        await writePointValue(
          selectedDevice.serialNumber,
          panelIdOf(selectedDevice),
          isInput ? 'input' : 'variable',
          row.inputNumber,
          point.raw,
          next
        );
        await writePidLoop(selectedDevice.serialNumber, panelIdOf(selectedDevice), row.index, { input_value: next });
        setLoops(prev => prev.map(item => (item.index === row.index ? { ...item, inputValue: next } : item)));
        // Keep the label book in step so the next Input pick reads the new value.
        setBook(prev => {
          const nextInputs = new Map(prev.inputs);
          const nextVariables = new Map(prev.variables);
          const target = isInput ? nextInputs : nextVariables;
          const existing = target.get(row.inputNumber);
          if (existing) target.set(row.inputNumber, { ...existing, value: next });
          return { inputs: nextInputs, variables: nextVariables };
        });
      } catch (err) {
        setError(err instanceof Error ? err.message : 'The write failed.');
      } finally {
        setBusyKey(null);
      }
    },
    [book, selectedDevice, panelIdOf]
  );

  const handleSearchChange = (event: React.ChangeEvent<HTMLInputElement>) => {
    setSearchQuery(event.target.value);
  };

  const pointOf = useCallback(
    (row: PidLoop) => ({
      input: describePoint(book, row.inputPanel, row.inputType, row.inputNumber),
      setpoint: describePoint(book, row.setpointPanel, row.setpointType, row.setpointNumber),
    }),
    [book]
  );

  const rowText = useCallback(
    (row: PidLoop): string => {
      const { input, setpoint } = pointOf(row);
      return [
        row.index + 1,
        input.name,
        (row.inputValue / 1000).toFixed(1),
        input.units,
        row.autoManual === PID_AUTO ? 'Auto' : 'Manual',
        (row.outputValue / 1000).toFixed(1),
        setpoint.name,
        (row.setpointValue / 1000).toFixed(1),
        setpoint.units,
        row.action === 0 ? '-' : '+',
        row.proportional,
        row.integral,
        row.timeType === PID_TIME_MIN ? 'Min' : 'Hour',
        (row.differential / 100).toFixed(2),
        row.bias,
      ].join(' ');
    },
    [pointOf]
  );

  const visibleLoops = useMemo(() => {
    const query = searchQuery.trim().toLowerCase();
    if (query === '') return loops;
    return loops.filter(row => rowText(row).toLowerCase().includes(query));
  }, [loops, searchQuery, rowText]);

  // Export the grid's text, column for column — the same text the desktop grid shows.
  const handleExport = useCallback(() => {
    if (loops.length === 0) return;
    const rows = loops.map(row => {
      const { input, setpoint } = pointOf(row);
      return {
        num: row.index + 1,
        input: input.name,
        value: (row.inputValue / 1000).toFixed(1),
        units: input.units,
        autoManual: row.autoManual === PID_AUTO ? 'Auto' : 'Manual',
        output: `${(row.outputValue / 1000).toFixed(1)}%`,
        setpoint: setpoint.name,
        setpointValue: (row.setpointValue / 1000).toFixed(1),
        setpointUnits: setpoint.units,
        action: row.action === 0 ? '-' : '+',
        proportional: row.proportional,
        integral: row.integral,
        time: row.timeType === PID_TIME_MIN ? 'Min' : 'Hour',
        derivative: (row.differential / 100).toFixed(2),
        bias: row.bias,
      };
    });
    const csvColumns: import('@t3-react/shared/utils/csvUtils').CsvColumn<(typeof rows)[number]>[] = [
      { header: 'NUM', accessor: r => String(r.num) },
      { header: 'Input', accessor: r => r.input },
      { header: 'Value', accessor: r => r.value },
      { header: 'Units', accessor: r => r.units },
      { header: 'A/M', accessor: r => r.autoManual },
      { header: 'Output', accessor: r => r.output },
      { header: 'Setpoint', accessor: r => r.setpoint },
      { header: 'Set V...', accessor: r => r.setpointValue },
      { header: 'Units', accessor: r => r.setpointUnits },
      { header: 'Action', accessor: r => r.action },
      { header: 'Prop', accessor: r => String(r.proportional) },
      { header: 'Int', accessor: r => String(r.integral) },
      { header: 'Time', accessor: r => r.time },
      { header: 'Der', accessor: r => r.derivative },
      { header: 'Bias', accessor: r => String(r.bias) },
    ];
    exportToCsv(rows, csvColumns, `pid_loops_${selectedDevice?.serialNumber || 'export'}.csv`);
  }, [loops, pointOf, selectedDevice]);

  useRegisterCsvHandlers(handleExport);

  /** An editable numeric cell: writes on blur / Enter, reverts on Escape. */
  const numericCell = (row: PidLoop, spec: NumericSpec, disabled = false) => (
    <PidNumericCell
      value={row[spec.local]}
      spec={spec}
      disabled={disabled}
      busy={busyKey === `${row.index}.${spec.local}`}
      onCommit={text => void commitNumeric(row, spec, text)}
    />
  );

  const columns: TableColumnDefinition<PidLoop>[] = useMemo(
    () => [
      // NUM
      createTableColumn<PidLoop>({
        columnId: 'num',
        compare: (a, b) => a.index - b.index,
        renderHeaderCell: () => <div className={styles.headerText}>NUM</div>,
        renderCell: row => (
          <TableCellLayout>
            <Text size={200}>{row.index + 1}</Text>
          </TableCellLayout>
        ),
      }),

      // Input — type IN3 / VAR2 / a point label to aim the loop at that point
      createTableColumn<PidLoop>({
        columnId: 'input',
        compare: (a, b) => pointOf(a).input.name.localeCompare(pointOf(b).input.name),
        renderHeaderCell: () => <div className={styles.headerText}>Input</div>,
        renderCell: row => (
          <TableCellLayout className={styles.editableCell}>
            <PidTextCell
              value={pointOf(row).input.name}
              busy={busyKey === `${row.index}.input`}
              placeholder="IN1"
              onCommit={text => void commitInput(row, text)}
            />
          </TableCellLayout>
        ),
      }),

      // Value (input_value / 1000) — editable: writes the point the loop reads
      createTableColumn<PidLoop>({
        columnId: 'value',
        compare: (a, b) => a.inputValue - b.inputValue,
        renderHeaderCell: () => <div className={styles.headerText}>Value</div>,
        renderCell: row => (
          <TableCellLayout className={styles.editableCell}>
            <PidNumericCell
              value={row.inputValue}
              spec={INPUT_VALUE_SPEC}
              disabled={false}
              busy={busyKey === `${row.index}.value`}
              onCommit={text => void commitValue(row, text)}
            />
          </TableCellLayout>
        ),
      }),

      // Input units
      createTableColumn<PidLoop>({
        columnId: 'units',
        compare: (a, b) => pointOf(a).input.units.localeCompare(pointOf(b).input.units),
        renderHeaderCell: () => <div className={styles.headerText}>Units</div>,
        renderCell: row => (
          <TableCellLayout className={styles.readOnlyCell}>{pointOf(row).input.units}</TableCellLayout>
        ),
      }),

      // A/M — switch only, header centred
      createTableColumn<PidLoop>({
        columnId: 'autoManual',
        compare: (a, b) => a.autoManual - b.autoManual,
        renderHeaderCell: () => <div className={styles.headerTextCenter}>A/M</div>,
        renderCell: row => {
          const key = `${row.index}.am`;
          const isManual = row.autoManual === PID_MANUAL;
          return (
            <TableCellLayout>
              <div className={styles.autoManualContainer}>
                <Switch
                  className={styles.autoManualSwitch}
                  checked={isManual}
                  disabled={busyKey === key}
                  onChange={() => {
                    const next = isManual ? PID_AUTO : PID_MANUAL;
                    void commit(row, { auto_manual: next }, { autoManual: next }, key);
                  }}
                />
              </div>
            </TableCellLayout>
          );
        },
      }),

      // Output — only writable in Manual, as on the desktop
      createTableColumn<PidLoop>({
        columnId: 'output',
        compare: (a, b) => a.outputValue - b.outputValue,
        renderHeaderCell: () => <div className={styles.headerText}>Output</div>,
        renderCell: row => (
          <TableCellLayout className={styles.editableCell}>
            {numericCell(row, OUTPUT_SPEC, row.autoManual !== PID_MANUAL)}
          </TableCellLayout>
        ),
      }),

      // Setpoint (the referenced point)
      createTableColumn<PidLoop>({
        columnId: 'setpoint',
        compare: (a, b) => pointOf(a).setpoint.name.localeCompare(pointOf(b).setpoint.name),
        renderHeaderCell: () => <div className={styles.headerText}>Setpoint</div>,
        renderCell: row => (
          <TableCellLayout className={styles.readOnlyCell}>{pointOf(row).setpoint.name}</TableCellLayout>
        ),
      }),

      // Set V... (setpoint_value / 1000)
      createTableColumn<PidLoop>({
        columnId: 'setpointValue',
        compare: (a, b) => a.setpointValue - b.setpointValue,
        renderHeaderCell: () => <div className={styles.headerText}>Set V...</div>,
        renderCell: row => (
          <TableCellLayout className={styles.readOnlyCell}>{(row.setpointValue / 1000).toFixed(1)}</TableCellLayout>
        ),
      }),

      // Setpoint units
      createTableColumn<PidLoop>({
        columnId: 'setpointUnits',
        compare: (a, b) => pointOf(a).setpoint.units.localeCompare(pointOf(b).setpoint.units),
        renderHeaderCell: () => <div className={styles.headerText}>Units</div>,
        renderCell: row => (
          <TableCellLayout className={styles.readOnlyCell}>{pointOf(row).setpoint.units}</TableCellLayout>
        ),
      }),

      // Action (- / +)
      createTableColumn<PidLoop>({
        columnId: 'action',
        compare: (a, b) => a.action - b.action,
        renderHeaderCell: () => <div className={styles.headerText}>Action</div>,
        renderCell: row => (
          <TableCellLayout className={styles.readOnlyCell}>{row.action === 0 ? '-' : '+'}</TableCellLayout>
        ),
      }),

      // Proportional
      createTableColumn<PidLoop>({
        columnId: 'proportional',
        compare: (a, b) => a.proportional - b.proportional,
        renderHeaderCell: () => <div className={styles.headerText}>Prop</div>,
        renderCell: row => (
          <TableCellLayout className={styles.editableCell}>{numericCell(row, PROPORTIONAL_SPEC)}</TableCellLayout>
        ),
      }),

      // Integral (reset)
      createTableColumn<PidLoop>({
        columnId: 'integral',
        compare: (a, b) => a.integral - b.integral,
        renderHeaderCell: () => <div className={styles.headerText}>Int</div>,
        renderCell: row => (
          <TableCellLayout className={styles.editableCell}>{numericCell(row, INTEGRAL_SPEC)}</TableCellLayout>
        ),
      }),

      // Time (repeats per Hour / Min)
      createTableColumn<PidLoop>({
        columnId: 'timeType',
        compare: (a, b) => a.timeType - b.timeType,
        renderHeaderCell: () => <div className={styles.headerText}>Time</div>,
        renderCell: row => {
          const key = `${row.index}.time`;
          return (
            <TableCellLayout className={styles.editableCell}>
              <select
                className={styles.editSelect}
                value={row.timeType === PID_TIME_MIN ? 'min' : 'hour'}
                disabled={busyKey === key}
                onChange={event => {
                  const next = event.target.value === 'min' ? PID_TIME_MIN : PID_TIME_HOUR;
                  void commit(row, { time_type: next }, { timeType: next }, key);
                }}
              >
                <option value="hour">Hour</option>
                <option value="min">Min</option>
              </select>
            </TableCellLayout>
          );
        },
      }),

      // Derivative (rate / 100)
      createTableColumn<PidLoop>({
        columnId: 'differential',
        compare: (a, b) => a.differential - b.differential,
        renderHeaderCell: () => <div className={styles.headerText}>Der</div>,
        renderCell: row => (
          <TableCellLayout className={styles.editableCell}>{numericCell(row, DERIVATIVE_SPEC)}</TableCellLayout>
        ),
      }),

      // Bias
      createTableColumn<PidLoop>({
        columnId: 'bias',
        compare: (a, b) => a.bias - b.bias,
        renderHeaderCell: () => <div className={styles.headerText}>Bias</div>,
        renderCell: row => (
          <TableCellLayout className={styles.editableCell}>{numericCell(row, BIAS_SPEC)}</TableCellLayout>
        ),
      }),
    ],
    [book, busyKey, pointOf, commit, commitNumeric, commitInput, commitValue]
  );

  return (
    <div className={styles.container}>
      <div className={styles.bladeContentContainer}>
        <div className={styles.bladeContentWrapper}>
          <div className={styles.bladeContent}>
            <div className={styles.partContent}>
              {error && (
                <div style={{ marginBottom: '12px', padding: '8px 12px', backgroundColor: '#fef6f6', borderRadius: '4px', display: 'flex', alignItems: 'center', gap: '8px' }}>
                  <ErrorCircleRegular style={{ color: '#d13438', fontSize: '16px', flexShrink: 0 }} />
                  <Text style={{ color: '#d13438', fontWeight: 500, fontSize: '13px' }}>{error}</Text>
                </div>
              )}

              {selectedDevice && (
                <>
                  <div className={styles.toolbar}>
                    <div className={styles.toolbarContainer}>
                      <div className={styles.searchInputWrapper}>
                        <SearchRegular className={styles.searchIcon} />
                        <input
                          className={styles.searchInput}
                          type="text"
                          placeholder="Search PID loops..."
                          value={searchQuery}
                          onChange={handleSearchChange}
                          spellCheck="false"
                          role="searchbox"
                          aria-label="Search PID loops"
                        />
                      </div>

                      <button
                        className={styles.toolbarButton}
                        onClick={handleRefreshFromDevice}
                        disabled={refreshing}
                        title="Read the PID loops from the device"
                        aria-label="Refresh from Device"
                      >
                        <ArrowClockwiseRegular />
                        <span>{refreshing ? 'Refreshing...' : 'Refresh'}</span>
                      </button>

                      <div className={styles.toolbarSeparator} role="separator" />

                      <Tooltip
                        content={brand(`PID loops of ${selectedDevice.nameShowOnTree} (SN: ${selectedDevice.serialNumber}). An edit is written to the device as soon as it is confirmed, the way the T3000 PID window writes. Output can only be set in Manual.`)}
                        relationship="description"
                      >
                        <button
                          className={`${styles.toolbarButton} ${styles.marginLeft8}`}
                          title="Information"
                          aria-label="Information about this page"
                        >
                          <InfoRegular />
                        </button>
                      </Tooltip>
                    </div>
                  </div>

                  <div style={{ padding: '0' }}>
                    <hr className={styles.overviewHr} />
                  </div>
                </>
              )}

              <div className={styles.dockingBody}>
                {isLoading && (
                  <div className={styles.loadingBar}>
                    <Spinner size="tiny" />
                    <Text size={200} weight="regular">Loading PID loops...</Text>
                  </div>
                )}

                {!selectedDevice && !isLoading && (
                  <div className={styles.noData}>
                    <div style={{ textAlign: 'center' }}>
                      <Text size={400} weight="semibold">No device selected</Text>
                      <br />
                      <Text size={200}>Please select a device from the tree to view pid loops</Text>
                    </div>
                  </div>
                )}

                {selectedDevice && (
                  <div className={styles.scrollContainer}>
                    <DataGrid
                      items={visibleLoops}
                      columns={columns}
                      sortable
                      style={{ width: '100%', border: '1px solid #d1d1d1', borderRadius: 0, backgroundColor: '#fff' }}
                    >
                      <DataGridHeader>
                        <DataGridRow>
                          {({ renderHeaderCell }) => (
                            <DataGridHeaderCell>{renderHeaderCell()}</DataGridHeaderCell>
                          )}
                        </DataGridRow>
                      </DataGridHeader>
                      <DataGridBody<PidLoop>>
                        {({ item, rowId }) => (
                          <DataGridRow<PidLoop> key={rowId}>
                            {({ renderCell }) => <DataGridCell>{renderCell(item)}</DataGridCell>}
                          </DataGridRow>
                        )}
                      </DataGridBody>
                    </DataGrid>
                  </div>
                )}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};

export default PIDLoopsPage;
