/**
 * Status Bar Component
 *
 * Bottom status bar showing connection info, statistics, and messages
 * Based on C++ T3000 MainFrm.cpp status bar implementation
 */

import React, { useEffect, useState } from 'react';
import {
  Button,
  Drawer,
  DrawerBody,
  DrawerHeader,
  DrawerHeaderTitle,
  makeStyles,
  mergeClasses,
  Tooltip,
} from '@fluentui/react-components';
import { ArrowClockwiseRegular, DismissRegular, Info16Regular } from '@fluentui/react-icons';
import type { MessageType } from '@t3-react/store/statusBarStore';
import { isSerialMismatchMessage } from '@t3-react/shared/services/panelDataRefreshService';
import { useBrandText } from '@t3-react/shared/hooks/useBrandText';
import { PAGE_REFRESH_EVENT } from '@t3-react/shared/hooks/usePageRefresh';

const useStyles = makeStyles({
  statusBar: {
    display: 'flex',
    height: '24px',
    backgroundColor: '#f0f0f0',
    borderTop: '1px solid #d1d1d1',
    fontSize: '11px',
    fontFamily: "'Segoe UI', system-ui, -apple-system, BlinkMacSystemFont, Roboto, Oxygen, Ubuntu, Cantarell, 'Open Sans', 'Helvetica Neue', sans-serif",
    color: '#323130',
    alignItems: 'center',
    overflow: 'hidden',
    userSelect: 'none',
  },
  statusBarError: {
    backgroundColor: '#fde7e9',
  },
  statusBarSuccess: {
    backgroundColor: '#dff6dd',
  },
  statusBarWarning: {
    backgroundColor: '#fff4ce',
  },
  pane: {
    padding: '0 8px',
    borderRight: '1px solid #d1d1d1',
    whiteSpace: 'nowrap',
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    display: 'flex',
    alignItems: 'center',
    height: '100%',
  },
  rxTxPane: {
    width: '220px',
    minWidth: '220px',
    flexShrink: 0,
  },
  connectionPane: {
    width: '240px',
    minWidth: '240px',
    flexShrink: 0,
  },
  protocolPane: {
    width: '180px',
    minWidth: '180px',
    flexShrink: 0,
  },
  messagePane: {
    flex: 1,
    minWidth: 0,
    gap: '6px',
    padding: '0 8px',
    whiteSpace: 'nowrap',
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    display: 'flex',
    alignItems: 'center',
    height: '100%',
  },
  messageText: {
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
    flex: 1,
  },
  infoIcon: {
    cursor: 'help',
    flexShrink: 0,
    display: 'flex',
    alignItems: 'center',
  },
  helpLink: {
    flexShrink: 0,
    padding: '0 2px',
    border: 'none',
    backgroundColor: 'transparent',
    color: '#0f6cbd',
    fontSize: '11px',
    fontWeight: 600,
    lineHeight: '16px',
    textDecorationLine: 'underline',
    textDecorationColor: '#0f6cbd',
    cursor: 'pointer',
    fontFamily: 'inherit',
    whiteSpace: 'nowrap',
    '&:hover': {
      color: '#115ea3',
      textDecorationColor: '#115ea3',
    },
  },
  helpIntro: {
    margin: 0,
    fontSize: '13px',
    lineHeight: '1.5',
    color: '#323130',
  },
  helpSteps: {
    margin: '8px 0 0',
    paddingLeft: '22px',
    fontSize: '13px',
    lineHeight: '1.9',
    color: '#323130',
  },
  helpNote: {
    margin: '12px 0 0',
    fontSize: '12px',
    lineHeight: '1.5',
    color: '#605e5c',
  },
  helpFooter: {
    display: 'flex',
    gap: '8px',
    marginTop: '14px',
  },
  messagePaneError: {
    color: '#a4262c',
    fontWeight: 600,
  },
  messagePaneSuccess: {
    color: '#0e700e',
    fontWeight: 600,
  },
  messagePaneWarning: {
    color: '#8a5d00',
    fontWeight: 600,
  },
  label: {
    fontWeight: 600,
    marginRight: '4px',
  },
  txLabel: {
    marginLeft: '12px',
  },
});

export interface StatusBarProps {
  rxCount?: number;
  txCount?: number;
  deviceName?: string;
  deviceSerialNumber?: number | null;
  devicePanelId?: number | null;
  protocol?: string;
  connectionType?: string;
  message?: string;
  messageType?: MessageType;
}

/**
 * Status Bar Component
 * Shows 4 panes: RX/TX stats, Building/Device info, Protocol info, and Messages
 */
export const StatusBar: React.FC<StatusBarProps> = ({
  rxCount = 0,
  txCount = 0,
  deviceName = '',
  deviceSerialNumber = null,
  devicePanelId = null,
  message = 'Ready',
  messageType = 'info',
}) => {
  const styles = useStyles();
  const brand = useBrandText();
  const [helpOpen, setHelpOpen] = useState(false);

  // The panel-mismatch error can only be fixed in T3000 itself: the device has to be
  // opened there once so its panel data exists for Action 17. Show the steps in a drawer.
  const showRefreshHelp = isSerialMismatchMessage(message);

  useEffect(() => {
    if (!showRefreshHelp && helpOpen) setHelpOpen(false);
  }, [showRefreshHelp, helpOpen]);

  // Check if message is long (more than 100 characters)
  const isLongMessage = message.length > 100;
  const helpDeviceName = deviceName || 'the device';

  // Format device label for Pane 1
  const deviceLabel = React.useMemo(() => {
    if (!deviceName) return 'No device selected';
    const sn = deviceSerialNumber != null ? `SN:${deviceSerialNumber}` : '';
    const panel = devicePanelId != null ? `Panel:${devicePanelId}` : '';
    const detail = [sn, panel].filter(Boolean).join(', ');
    return detail ? `${deviceName} (${detail})` : deviceName;
  }, [deviceName, deviceSerialNumber, devicePanelId]);

  // Get message pane class based on message type
  const messagePaneClass = React.useMemo(() => {
    switch (messageType) {
      case 'error':
        return mergeClasses(styles.messagePane, styles.messagePaneError);
      case 'success':
        return mergeClasses(styles.messagePane, styles.messagePaneSuccess);
      case 'warning':
        return mergeClasses(styles.messagePane, styles.messagePaneWarning);
      default:
        return styles.messagePane;
    }
  }, [messageType, styles]);

  // Get status bar class based on message type (for full-width background)
  const statusBarClass = React.useMemo(() => {
    switch (messageType) {
      case 'error':
        return mergeClasses(styles.statusBar, styles.statusBarError);
      case 'success':
        return mergeClasses(styles.statusBar, styles.statusBarSuccess);
      case 'warning':
        return mergeClasses(styles.statusBar, styles.statusBarWarning);
      default:
        return styles.statusBar;
    }
  }, [messageType, styles]);

  return (
    <div className={statusBarClass}>
      {/* Pane 0: RX/TX Statistics */}
      <div className={`${styles.pane} ${styles.rxTxPane}`}>
        <span className={styles.label}>RX:</span>
        <span>{rxCount}</span>
        <span className={mergeClasses(styles.label, styles.txLabel)}>TX:</span>
        <span>{txCount}</span>
      </div>

      {/* Pane 1: Device Info — device name, serial number, panel ID */}
      <div className={`${styles.pane} ${styles.connectionPane}`}>
        {deviceLabel}
      </div>

      {/* Pane 2: Protocol Info (stretches) */}
      {/* <div className={`${styles.pane} ${styles.protocolPane}`}>
        {protocolInfo}
      </div> */}

      {/* Pane 3: Messages - colored based on type */}
      <div className={messagePaneClass}>
        <span className={styles.messageText}>{message}</span>
        {showRefreshHelp && (
          <button
            type="button"
            className={styles.helpLink}
            onClick={() => setHelpOpen(true)}
            title={brand('How to refresh this device from T3000')}
          >
            How to refresh
          </button>
        )}
        {isLongMessage && (
          <Tooltip
            content={message}
            relationship="description"
            positioning="above-start"
          >
            <span className={styles.infoIcon}>
              <Info16Regular />
            </span>
          </Tooltip>
        )}
      </div>

      {/* How-to-refresh drawer — only for the panel-mismatch (device not loaded) error */}
      {showRefreshHelp && (
        <Drawer
          type="overlay"
          position="end"
          size="small"
          open={helpOpen}
          onOpenChange={(_, s) => {
            if (!s.open) setHelpOpen(false);
          }}
        >
          <DrawerHeader>
            <DrawerHeaderTitle
              action={
                <Button
                  appearance="subtle"
                  aria-label="Close"
                  icon={<DismissRegular />}
                  onClick={() => setHelpOpen(false)}
                />
              }
            >
              How to refresh
            </DrawerHeaderTitle>
          </DrawerHeader>
          <DrawerBody>
            <p className={styles.helpIntro}>
              {brand('T3000')} has not loaded <strong>{helpDeviceName}</strong> yet. Could you help retry with these
              steps:
            </p>
            <ol className={styles.helpSteps}>
              <li>Double-click <strong>{helpDeviceName}</strong> in the {brand('T3000')} device tree.</li>
              <li>Wait for the status bar to show 100% loaded.</li>
              <li>Click Refresh on the front panel to reload.</li>
            </ol>
            <p className={styles.helpNote}>
              The message clears as soon as {brand('T3000')} has loaded the device and the data is refreshed.
            </p>
            <div className={styles.helpFooter}>
              <Button
                appearance="primary"
                size="small"
                icon={<ArrowClockwiseRegular />}
                onClick={() => {
                  setHelpOpen(false);
                  window.dispatchEvent(new CustomEvent(PAGE_REFRESH_EVENT));
                }}
              >
                Try refresh again
              </Button>
              <Button appearance="secondary" size="small" onClick={() => setHelpOpen(false)}>
                Close
              </Button>
            </div>
          </DrawerBody>
        </Drawer>
      )}
    </div>
  );
};
