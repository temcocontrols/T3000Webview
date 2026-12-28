/**
 * Programming Drawer - the Control Basic editor: the program's source, the log that answers for it, the
 * memory panel, and six actions - Send, Clear, Renumber, Load, Save and Refresh.
 *
 * The text is the device's: the drawer reads it through webview action 24 and hands it back through
 * action 25, so the compiler and the disassembler stay where they already are, in the C++
 * (see services/programCodeService.ts).
 */

import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  Badge,
  Drawer,
  DrawerBody,
  DrawerHeader,
  DrawerHeaderTitle,
  Button,
} from '@fluentui/react-components';
import {
  Dismiss24Regular,
  SaveRegular,
  FolderOpenRegular,
  ArrowClockwiseRegular,
  SendRegular,
  DeleteRegular,
  QuestionCircleRegular,
  NumberSymbolRegular,
} from '@fluentui/react-icons';
import Editor from '@monaco-editor/react';
import '@t3-react/shared/monacoSetup';
import { readProgramCode, writeProgramCode } from '../services/programCodeService';
import styles from './ProgrammingDrawer.module.css';

interface ProgramPoint {
  serialNumber: number;
  programId?: string;
  switchNode?: string;
  programLabel?: string;
  programList?: string;
  programSize?: string;
  programPointer?: string;
  programStatus?: string;
  autoManual?: string;
}

interface ProgrammingDrawerProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  selectedProgram: ProgramPoint | null;
  /** The device the program belongs to, for the log line the API writes. */
  serialNumber?: number;
  /** The device's BACnet object instance: which panel the read and the write go to. */
  objectInstance?: number;
  /** Called after a program was sent, so the page can re-read the grid. */
  onWritten?: () => void;
}

/** The device's program pool: 2000 bytes (BacnetProgramEdit.cpp: `bac_program_pool_size = 2000`). */
const PROGRAM_POOL = 2000;

/** `PRG7` -> 6: the device numbers programs from 1, the protocol from 0. */
function indexOf(programId: string | undefined): number {
  const digits = parseInt((programId ?? '').replace(/\D+/g, ''), 10);
  return Number.isFinite(digits) && digits > 0 ? digits - 1 : -1;
}

/** Renumber the lines 10, 20, 30 ... as the desktop editor's Renumber does, leaving blank lines alone. */
function renumbered(text: string): string {
  let next = 10;
  return text
    .split(/\r?\n/)
    .map((line) => {
      const body = line.replace(/^\s*\d+\s*/, '').trimEnd();
      if (body.trim() === '') {
        return '';
      }
      const numbered = `${next} ${body}`;
      next += 10;
      return numbered;
    })
    .join('\n');
}

export const ProgrammingDrawer: React.FC<ProgrammingDrawerProps> = ({
  open,
  onOpenChange,
  selectedProgram,
  serialNumber,
  objectInstance,
  onWritten,
}) => {
  const [programCode, setProgramCode] = useState('');
  const [output, setOutput] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [size, setSize] = useState<number | undefined>(undefined);
  const [free, setFree] = useState<number>(PROGRAM_POOL);
  const fileInput = useRef<HTMLInputElement>(null);
  const logRef = useRef<HTMLDivElement>(null);

  const programId = selectedProgram?.programId ?? '';
  const index = indexOf(programId);
  const say = useCallback((lines: string[]) => setOutput(lines), []);

  /** Read the program from the device and show what the desktop editor would show. */
  const loadFromDevice = useCallback(async () => {
    if (index < 0) {
      return;
    }
    setBusy(true);
    say([`Reading program ${index + 1} from the device...`]);
    try {
      const read = await readProgramCode(index, serialNumber, objectInstance);
      setProgramCode(read.code);
      setSize(read.size);
      setFree(read.free);
      say([`Read ${read.size} bytes, ${read.free} free.`]);
    } catch (error) {
      say([error instanceof Error ? error.message : 'Reading the program failed.']);
    } finally {
      setBusy(false);
    }
  }, [index, serialNumber, objectInstance, say]);

  // A drawer that opens on a program reads it; closing keeps nothing of the last one.
  useEffect(() => {
    if (!open) {
      return;
    }
    setProgramCode('');
    setSize(undefined);
    setFree(PROGRAM_POOL);
    void loadFromDevice();
  }, [open, loadFromDevice]);

  const handleSend = useCallback(async () => {
    if (index < 0 || busy) {
      return;
    }
    setBusy(true);
    say(['Compiling program...', 'Sending to device...']);
    try {
      const written = await writeProgramCode(index, programCode, serialNumber, objectInstance);
      setSize(written.size);
      setFree(written.free);
      say([
        written.message,
        `Total size ${PROGRAM_POOL} bytes.`,
        `Already used ${written.size}`,
      ]);
      onWritten?.();
    } catch (error) {
      // The compiler's own words: it says which line it could not read.
      const text = error instanceof Error ? error.message : 'The program could not be sent.';
      say(['Errors, program NOT sent!', ...text.split(/\r?\n/).filter((line) => line.trim() !== '')]);
    } finally {
      setBusy(false);
    }
  }, [busy, index, onWritten, programCode, say, serialNumber, objectInstance]);

  const handleClear = useCallback(() => {
    setProgramCode('');
    say(['Editor cleared.']);
  }, [say]);

  const handleLoad = useCallback(() => {
    fileInput.current?.click();
  }, []);

  const handleSave = useCallback(() => {
    const blob = new Blob([programCode], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = `${programId || 'program'}.txt`;
    link.click();
    URL.revokeObjectURL(url);
    say([`Saved ${programId || 'program'}.txt`]);
  }, [programCode, programId, say]);

  const handleRenumber = useCallback(() => {
    setProgramCode((text) => renumbered(text));
    say(['Lines renumbered 10, 20, 30 ...']);
  }, [say]);

  const handleHelp = useCallback(() => {
    say([
      'Control Basic:',
      '- Send      compiles the text and writes it to the device',
      '- Clear     empties the editor',
      '- Renumber  numbers the lines 10, 20, 30 ...',
      '- Load      reads a .txt file into the editor',
      '- Save      writes the editor to a .txt file',
      '- Refresh   reads the program back from the device',
      '',
      'A label, Status or Auto/Manual is changed on the Programs grid, not here.',
    ]);
  }, [say]);

  const usedPercent = Math.min(100, Math.round(((size ?? 0) / PROGRAM_POOL) * 100));
  const statusText = selectedProgram?.programStatus ?? '';
  const isOn = statusText.toLowerCase() === 'on' || statusText === '1';
  const lineCount = programCode === '' ? 0 : programCode.split('\n').length;

  // The log follows its own last line, the way a console does.
  useEffect(() => {
    const log = logRef.current;
    if (log) {
      log.scrollTop = log.scrollHeight;
    }
  }, [output]);

  return (
    <Drawer
      type="overlay"
      separator
      open={open}
      onOpenChange={(_, { open: isOpen }) => onOpenChange(isOpen)}
      position="end"
      style={{ width: 'min(760px, 96vw)' }}
    >
      <DrawerHeader className={styles.header}>
        <DrawerHeaderTitle
          action={
            <Button
              appearance="subtle"
              aria-label="Close"
              icon={<Dismiss24Regular />}
              onClick={() => onOpenChange(false)}
            />
          }
        >
          <div className={styles.heading}>
            <div className={styles.title}>
              <span>Control Basic</span>
              <span className={styles.title__program}>{selectedProgram?.programId || ''}</span>
            </div>
            {selectedProgram && (
              <div className={styles.subtitle}>
                <span className={styles.subtitle__label} title={selectedProgram.programLabel || ''}>
                  {selectedProgram.programLabel || 'No description'}
                </span>
                <Badge appearance="filled" color={isOn ? 'success' : 'warning'} size="small">
                  {isOn ? 'ON' : 'OFF'}
                </Badge>
              </div>
            )}
          </div>
        </DrawerHeaderTitle>
      </DrawerHeader>
      <DrawerBody className={styles.body}>
        {selectedProgram && (
          <div className={styles.content}>
            {/* One row of actions: what writes the device, what touches the file, and Help on its own. */}
            <div className={styles.toolbar}>
              <div className={styles.toolbar__group}>
                <Button
                  className={`${styles.action} ${styles.accent}`}
                  appearance="subtle"
                  icon={<SendRegular style={{ fontSize: '14px' }} />}
                  size="small"
                  disabled={busy || index < 0}
                  onClick={() => { void handleSend(); }}
                >
                  Send
                </Button>
                <Button
                  className={styles.action}
                  appearance="subtle"
                  icon={<DeleteRegular style={{ fontSize: '14px' }} />}
                  size="small"
                  disabled={busy}
                  onClick={handleClear}
                >
                  Clear
                </Button>
                <Button
                  className={styles.action}
                  appearance="subtle"
                  icon={<NumberSymbolRegular style={{ fontSize: '14px' }} />}
                  size="small"
                  disabled={busy}
                  onClick={handleRenumber}
                >
                  Renumber
                </Button>
              </div>
              <span className={styles.toolbar__rule} aria-hidden="true" />
              <div className={styles.toolbar__group}>
                <Button
                  className={styles.action}
                  appearance="subtle"
                  icon={<FolderOpenRegular style={{ fontSize: '14px' }} />}
                  size="small"
                  disabled={busy}
                  onClick={handleLoad}
                >
                  Load
                </Button>
                <Button
                  className={styles.action}
                  appearance="subtle"
                  icon={<SaveRegular style={{ fontSize: '14px' }} />}
                  size="small"
                  disabled={busy}
                  onClick={handleSave}
                >
                  Save
                </Button>
                <Button
                  className={styles.action}
                  appearance="subtle"
                  icon={<ArrowClockwiseRegular style={{ fontSize: '14px' }} />}
                  size="small"
                  disabled={busy || index < 0}
                  onClick={() => { void loadFromDevice(); }}
                >
                  Refresh
                </Button>
              </div>
              <span className={styles.toolbar__spacer} />
              <Button
                className={styles.action}
                appearance="subtle"
                icon={<QuestionCircleRegular style={{ fontSize: '14px' }} />}
                size="small"
                onClick={handleHelp}
              >
                Help
              </Button>
            </div>

            {/* The file the Load button opens: .txt, as the desktop dialogs use. */}
            <input
              ref={fileInput}
              type="file"
              accept=".txt,text/plain"
              style={{ display: 'none' }}
              onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = '';
                if (!file) {
                  return;
                }
                void file.text().then((text) => {
                  setProgramCode(text.replace(/\r\n/g, '\n'));
                  say([`Loaded ${file.name}`]);
                });
              }}
            />

            {/* The program's text, in the editor this drawer has always used. */}
            <div className={styles.editor}>
              <div className={styles.editor__bar}>
                <span>Control Basic source</span>
                <span className={styles.editor__hint}>{busy ? 'Working...' : `${lineCount} lines`}</span>
              </div>
              <div className={styles.editor__body}>
              <Editor
                height="100%"
                defaultLanguage="vb"
                value={programCode}
                onChange={(value) => setProgramCode(value || '')}
                theme="vs"
                options={{
                  minimap: { enabled: false },
                  fontSize: 11,
                  lineHeight: 18,
                  fontFamily: 'Consolas, "Courier New", monospace',
                  scrollBeyondLastLine: false,
                  automaticLayout: true,
                  wordWrap: 'on',
                  wrappingIndent: 'same',
                  lineNumbers: 'on',
                  glyphMargin: false,
                  folding: false,
                  lineDecorationsWidth: 10,
                  lineNumbersMinChars: 3,
                  renderLineHighlight: 'all',
                  scrollbar: {
                    vertical: 'visible',
                    horizontal: 'hidden',
                    verticalScrollbarSize: 6,
                    horizontalScrollbarSize: 6,
                  },
                }}
              />
              </div>
            </div>

            {/* What just happened, and where the program sits. */}
            <div className={styles.panels}>
              <section className={styles.panel}>
                <h3 className={styles.panel__head}>Information</h3>
                <div className={styles.log} ref={logRef} role="log" aria-live="polite">
                  {output.map((line, at) => (
                    <div key={at} className={line.startsWith('Errors') ? styles.log__error : styles.log__line}>
                      {line === '' ? '\u00a0' : line}
                    </div>
                  ))}
                </div>
              </section>

              <section className={`${styles.panel} ${styles['panel--memory']}`}>
                <h3 className={styles.panel__head}>Memory</h3>
                <div className={styles.memory}>
                  <div className={styles.memory__row}>
                    <span>Pool</span>
                    <b>{PROGRAM_POOL} bytes</b>
                  </div>
                  <div
                    className={styles.memory__bar}
                    role="progressbar"
                    aria-valuenow={usedPercent}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    title={`${usedPercent}% of the pool used`}
                  >
                    <span style={{ width: `${usedPercent}%` }} />
                  </div>
                  <div className={styles.memory__row}>
                    <span>Program</span>
                    <b>{size ?? 0}</b>
                  </div>
                  <div className={styles.memory__row}>
                    <span>Free</span>
                    <b>{free}</b>
                  </div>
                </div>
              </section>
            </div>
          </div>
        )}
      </DrawerBody>
    </Drawer>
  );
};
