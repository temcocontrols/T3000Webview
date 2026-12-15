/**
 * DeployDeviceDrawer — single reusable "Deploy to Device" UI (Fluent UI drawer).
 *
 * Shown by BOTH the EEZ editor toolbar and the Design Hub project detail page,
 * so every deploy entry point uses the same UI + logic:
 *   - top: project info + status badge
 *   - middle: device picker (grouped by building, online first, offline collapsible)
 *   - deploy button + inline progress/result
 *   - bottom: deploy log history (designHubService.listDeployLogs)
 *
 * Deploy execution is delegated to deployService.deployEezProject() for EEZ/LVGL
 * projects; hosts can pass an `onDeploy` fallback for non-EEZ types (e.g. HVAC).
 *
 * The log below is this drawer's own — a factory reset written by the sibling
 * *Reset Device UI* drawer also lands here (tagged `RESET`), because it is device
 * history the deploy drawer is the place to read.
 */
import React, { useEffect, useMemo, useState } from "react";
import {
    Button,
    Checkbox,
    Drawer,
    DrawerBody,
    DrawerHeader,
    DrawerHeaderTitle,
    FluentProvider,
    webLightTheme,
    Spinner,
    Tooltip,
} from "@fluentui/react-components";
import {
    DismissRegular,
    RocketRegular,
    CheckmarkCircleRegular,
    DismissCircleRegular,
    Desktop20Regular,
    ChevronDownRegular,
    ChevronRightRegular,
    ArrowResetRegular,
} from "@fluentui/react-icons";
import type { DeployLogEntry, DeployStepInfo } from "../types";
import type { CompatReport } from "project-editor/build/device-compat";
import { designHubService } from "../services/designHubService";
import {
    DeployDevice as DeployDeviceType,
    DeployTarget,
    deployEezProject,
    fetchDeployDevices,
    readPanelUiMode,
} from "../services/deployService";
import type { UiModeState } from "../services/deployService";
import styles from "../pages/DesignHubPage.module.css";

/** Minimal project shape the drawer needs (HubProject is compatible). */
export interface DeployProjectInfo {
    id: string;
    name: string;
    engine: "eez" | "hvac" | "simulator" | "hub";
    folder?: string;
    serialNumber?: number;
    lvglVersion?: string;
    pages?: number;
    widgets?: number;
    fileSize?: number;
    status?: string;
    building?: string;
    floor?: string;
    room?: string;
}

interface Props {
    open: boolean;
    onClose: () => void;
    project: DeployProjectInfo;
    /** In-memory EEZ project (editor); service loads from disk when omitted. */
    eezProject?: any;
    /** EEZ project file path; for the hub it's derived from project.folder. */
    filePath?: string;
    /** Fallback executor for non-EEZ project engines (e.g. HVAC refresh). */
    onDeploy?: (device: DeployTarget) => Promise<{ success: boolean; message: string }>;
    /** Called after a deploy attempt finishes (for host-side refresh). */
    onDeployed?: (result: { success: boolean; message: string }) => void;
    /** Persist the in-memory EEZ project to disk before pushing (editor path).
     *  Runs as the first, logged deploy step. */
    onSaveProject?: () => Promise<void>;
    /** Host hook for the "Reset Device UI" link (opens the sibling drawer). */
    onOpenReset?: () => void;
}

const statusBadge = (status?: string) => {
    if (status === "deployed") {
        return (
            <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12, fontWeight: 600, color: "#25632d", background: "#e9f4ea", borderRadius: 999, padding: "3px 10px" }}>
                <span style={{ width: 7, height: 7, borderRadius: "50%", background: "#2e9b4f" }} /> Deployed
            </span>
        );
    }
    if (status === "bound") {
        return (
            <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12, fontWeight: 600, color: "#0f5fa8", background: "#e8f2fb", borderRadius: 999, padding: "3px 10px" }}>
                <span style={{ width: 7, height: 7, borderRadius: "50%", background: "#0078d4" }} /> Bound
            </span>
        );
    }
    return (
        <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12, fontWeight: 600, color: "#6b7f94", background: "#eef1f6", borderRadius: 999, padding: "3px 10px" }}>
            Not deployed
        </span>
    );
};

/**
 * Plain-language version of what the panel is doing with the deployed screens.
 *
 * Read-only on purpose: the switch itself (`auto | json | compiled`) is a device
 * setting persisted in NVS and written through the panel's own REST API, so this
 * drawer only reports what it found — it never offers to change it.
 */
function uiModeNote(state: UiModeState | null, hasDevice: boolean, online: boolean): string {
    if (!hasDevice) return "Pick a device to read its UI mode.";
    if (!online) return "This device is offline — connect it to read its UI mode.";
    if (!state) return "";
    if (state.mode_failed) {
        return "auto wanted the deployed screens but could not serve them — the panel fell back to the compiled UI.";
    }
    if (state.mode === "auto") {
        return state.ui_mode === "json"
            ? "auto · a screen set is deployed, so the panel is drawing it."
            : "auto · no usable screen set yet, so the panel is on the compiled UI.";
    }
    if (state.mode === "compiled") {
        return "Compiled · the deployed screens are ignored.";
    }
    return "JSON · the panel draws the deployed screens only.";
}

function timeAgo(iso: string): string {
    try {
        const s = Math.max(1, Math.floor((Date.now() - new Date(iso).getTime()) / 1000));
        if (s < 60) return `${s}s ago`;
        if (s < 3600) return `${Math.floor(s / 60)}m ago`;
        if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
        return `${Math.floor(s / 86400)}d ago`;
    } catch {
        return "";
    }
}

const DeployLogRow: React.FC<{
    log: DeployLogEntry;
    open: boolean;
    onToggle: () => void;
}> = ({ log, open, onToggle }) => {
    const hasDetail =
        (log.screens && log.screens.length > 0) ||
        (log.images && log.images.length > 0) ||
        (log.steps && log.steps.length > 0);
    return (
        <div style={{ borderBottom: "1px solid #f4f6fa" }}>
            <div
                onClick={onToggle}
                style={{ display: "flex", alignItems: "center", gap: 8, padding: "6px 2px", cursor: hasDetail ? "pointer" : "default", userSelect: "none" }}
            >
                {/*
                 * A status word would repeat on every row and a bare dot says
                 * nothing, so the mark is the same glyph pair the step lists use.
                 */}
                <span
                    style={{
                        flexShrink: 0,
                        width: 14,
                        display: "flex",
                        justifyContent: "center",
                        fontSize: 12,
                        color: log.status === "success" ? "#2e9b4f" : log.status === "error" ? "#d13438" : "#b8860b",
                    }}
                >
                    {log.status === "success" ? "✔" : log.status === "error" ? "✖" : "▲"}
                </span>
                <span style={{ fontSize: 11, color: "#4a5a6c", fontWeight: 600, flexShrink: 0, fontVariantNumeric: "tabular-nums" }}>
                    {timeAgo(log.timestamp)}
                </span>
                {/* A factory reset shares the log with deploys — mark it, or the
                    row reads as a deploy that returned no screens. */}
                {log.kind === "reset" && (
                    <span
                        style={{
                            fontSize: 10,
                            fontWeight: 700,
                            flexShrink: 0,
                            color: "#8a5a00",
                            background: "#fff4d6",
                            borderRadius: 3,
                            padding: "1px 4px",
                        }}
                    >
                        RESET
                    </span>
                )}
                <span style={{ fontSize: 11, fontWeight: 600, color: "#1c2b3a", flexShrink: 0, maxWidth: "45%", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                    {log.deviceName ?? (log.serialNumber ? `SN ${log.serialNumber}` : "")}
                </span>
                <span style={{ fontSize: 11, color: "#7a8699", flex: 1, minWidth: 0, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                    {log.message}
                </span>
                {hasDetail &&
                    (open ? (
                        <ChevronDownRegular style={{ fontSize: 12, flexShrink: 0, color: "#7a8699" }} />
                    ) : (
                        <ChevronRightRegular style={{ fontSize: 12, flexShrink: 0, color: "#7a8699" }} />
                    ))}
            </div>
            {open && hasDetail && (
                <div style={{ padding: "2px 2px 8px 22px", fontSize: 11, color: "#4a5a6c", lineHeight: 1.6 }}>
                    {log.steps && log.steps.length > 0 && (
                        <div style={{ marginBottom: 6 }}>
                            <div style={{ fontWeight: 600, color: "#1c2b3a", marginBottom: 2 }}>Steps</div>
                            {log.steps.map((s) => (
                                <div key={s.id} style={{ display: "flex", alignItems: "baseline", gap: 6 }}>
                                    <span style={{ color: s.status === "error" ? "#d13438" : s.status === "skipped" ? "#b8860b" : "#2e9b4f" }}>
                                        {s.status === "error" ? "✖" : s.status === "skipped" ? "—" : "✔"}
                                    </span>
                                    <span>{s.label}</span>
                                    {s.detail && <span style={{ color: "#7a8699" }}>· {s.detail}</span>}
                                </div>
                            ))}
                        </div>
                    )}
                    {log.screens && log.screens.length > 0 && (
                        <div style={{ marginBottom: 4 }}>
                            <span style={{ fontWeight: 600, color: "#1c2b3a" }}>Screens ({log.screens.length}): </span>
                            {log.screens.join(", ")}
                        </div>
                    )}
                    {log.images && log.images.length > 0 && (
                        <div>
                            <span style={{ fontWeight: 600, color: "#1c2b3a" }}>Images ({log.images.length}): </span>
                            {log.images.map((img) => `${img.name} (${img.width}×${img.height})`).join(", ")}
                        </div>
                    )}
                </div>
            )}
        </div>
    );
};

export const DeployDeviceDrawer: React.FC<Props> = ({
    open,
    onClose,
    project,
    eezProject,
    filePath,
    onDeploy,
    onDeployed,
    onSaveProject,
    onOpenReset,
}) => {
    const [devices, setDevices] = useState<DeployDeviceType[]>([]);
    const [loadingDevices, setLoadingDevices] = useState(false);
    const [deviceSerial, setDeviceSerial] = useState<number | "">("");
    const [deploying, setDeploying] = useState(false);
    const [result, setResult] = useState<{
        success: boolean;
        message: string;
        compatibility?: CompatReport;
    } | null>(null);
    const [logs, setLogs] = useState<DeployLogEntry[]>([]);
    const [expandedLog, setExpandedLog] = useState<number | null>(null);
    const [showOffline, setShowOffline] = useState(false);
    const [steps, setSteps] = useState<DeployStepInfo[]>([]);
    /**
     * A bound project lists only its own panel; expanding to the whole group is a
     * deliberate step, so a stray click in a long device list cannot retarget a
     * deploy. Same rule as the *Reset Device UI* drawer.
     */
    const [showAllDevices, setShowAllDevices] = useState(false);
    /** The log shows the two newest runs; the rest are one click away. */
    const [showAllLogs, setShowAllLogs] = useState(false);
    /** Explicit confirmation before a deploy moves the project's binding (N29). */
    const [rebindConfirmed, setRebindConfirmed] = useState(false);
    /** The whole log section starts folded — history is not what the drawer is for. */
    const [logOpen, setLogOpen] = useState(false);
    /** Compatibility findings collapse to a one-line summary. */
    const [showFindings, setShowFindings] = useState(false);
    /** Tri-state UI mode of the picked device (auto | json | compiled). */
    const [uiMode, setUiMode] = useState<UiModeState | null>(null);
    const [uiModeBusy, setUiModeBusy] = useState(false);
    const [uiModeError, setUiModeError] = useState<string | null>(null);
    const reloadLogs = () => {
        setLogs(designHubService.listDeployLogs(project.id));
        setExpandedLog(null);
    };

    useEffect(() => {
        if (open) {
            setResult(null);
            setDeploying(false);
            setSteps([]);
            setLoadingDevices(true);
            setDeviceSerial("");
            setShowAllDevices(false);
            setShowAllLogs(false);
            setLogOpen(false);
            setShowFindings(false);
            fetchDeployDevices()
                .then((list) => {
                    setDevices(list);
                    if (project.serialNumber && list.some((d) => d.serialNumber === project.serialNumber)) {
                        setDeviceSerial(project.serialNumber!);
                    }
                })
                .finally(() => setLoadingDevices(false));
            reloadLogs();
        }
    }, [open, project.id, project.serialNumber]);

    const { onlineGroups, offlineList } = useMemo(() => {
        const online = devices.filter((d) => d.online);
        const offline = devices.filter((d) => !d.online);
        const map = new Map<string, DeployDeviceType[]>();
        for (const d of online) {
            const b = d.building || "Unassigned";
            if (!map.has(b)) map.set(b, []);
            map.get(b)!.push(d);
        }
        for (const list of map.values()) list.sort((a, b) => a.name.localeCompare(b.name));
        const groups = [...map.entries()].sort((a, b) => a[0].localeCompare(b[0]));
        offline.sort((a, b) => a.name.localeCompare(b.name));
        return { onlineGroups: groups, offlineList: offline };
    }, [devices]);

    const selectedDevice = useMemo(
        () => devices.find((d) => d.serialNumber === deviceSerial) ?? null,
        [devices, deviceSerial]
    );

    /** The panel this project is bound to (the drawer preselects it for that reason). */
    const boundDevice = useMemo(
        () => devices.find((d) => d.serialNumber === project.serialNumber) ?? null,
        [devices, project.serialNumber]
    );

    /**
     * The picked device is not the one this project is bound to. Deploying would
     * move the binding onto it, so it needs an explicit confirmation first (N29).
     * An unbound project has no mismatch — picking a device is how it gets bound.
     */
    const rebindTarget =
        project.serialNumber && deviceSerial && deviceSerial !== project.serialNumber
            ? selectedDevice
            : null;

    useEffect(() => {
        setRebindConfirmed(false);
    }, [deviceSerial, open]);

    // Read the panel's UI mode when the picked device changes. A failure here is
    // not a deploy failure — older firmware has no /ui-mode at all.
    useEffect(() => {
        setUiMode(null);
        setUiModeError(null);
        if (!open || !selectedDevice?.ip || !selectedDevice.online) return;
        let cancelled = false;
        setUiModeBusy(true);
        readPanelUiMode({
            serialNumber: selectedDevice.serialNumber,
            ip: selectedDevice.ip,
            panelId: selectedDevice.panelId,
        })
            .then((state) => {
                if (!cancelled) setUiMode(state);
            })
            .catch((e: any) => {
                if (!cancelled) setUiModeError(e?.message || String(e));
            })
            .finally(() => {
                if (!cancelled) setUiModeBusy(false);
            });
        return () => {
            cancelled = true;
        };
    }, [open, selectedDevice]);

    const handleDeploy = async () => {
        if (!deviceSerial) {
            setResult({ success: false, message: "Select a device first." });
            return;
        }
        const dev = devices.find((d) => d.serialNumber === deviceSerial);
        if (!dev) return;
        if (rebindTarget && !rebindConfirmed) {
            setResult({
                success: false,
                message: `This project is bound to SN ${project.serialNumber}. Tick the confirmation to move the binding to ${rebindTarget.name} (SN ${rebindTarget.serialNumber}) before deploying.`,
            });
            return;
        }
        setSteps([]);
        const target: DeployTarget = {
            serialNumber: dev.serialNumber,
            deviceName: dev.name,
            ip: dev.ip,
            panelId: dev.panelId,
            building: dev.building,
        };
        setDeploying(true);
        setResult(null);
        try {
            let res: { success: boolean; message: string; compatibility?: CompatReport };
            if (project.engine === "eez") {
                const path =
                    filePath ??
                    (project.folder ? `project/${project.folder}/${project.folder}.eez-project` : "");
                if (!path) {
                    res = { success: false, message: "Cannot resolve the EEZ project path." };
                } else {
                    res = await deployEezProject({
                        hubProject: project as any,
                        project: eezProject,
                        filePath: path,
                        device: target,
                        save: onSaveProject,
                        onStep: (s) => setSteps((prev) => [...prev, s]),
                    });
                }
            } else if (onDeploy) {
                res = await onDeploy(target);
            } else {
                res = { success: false, message: "Deploy is not supported for this project type." };
            }
            setResult(res);
            reloadLogs();
            onDeployed?.(res);
            // A successful deploy can flip `auto` from the compiled UI to the
            // deployed screens, so re-read the mode instead of showing stale state.
            if (res.success && dev.ip && dev.online) {
                readPanelUiMode({ serialNumber: dev.serialNumber, ip: dev.ip, panelId: dev.panelId })
                    .then(setUiMode)
                    .catch(() => undefined);
            }
        } catch (e: any) {
            setResult({ success: false, message: e?.message || String(e) });
        } finally {
            setDeploying(false);
        }
    };

    return (
        <FluentProvider theme={webLightTheme}>
            <Drawer open={open} onOpenChange={(_, d) => !d.open && onClose()} position="end" type="overlay" size="medium">
                <DrawerHeader style={{ paddingLeft: 15, paddingTop: 10 }}>
                    <DrawerHeaderTitle
                        style={{ fontSize: 18 }}
                        action={
                            <Button appearance="subtle" icon={<DismissRegular />} onClick={onClose} aria-label="Close" />
                        }
                    >
                        <span style={{ fontSize: 14 }}>Deploy to Device</span>
                    </DrawerHeaderTitle>
                </DrawerHeader>
                <DrawerBody className={styles.thinScrollbar} style={{ display: "flex", flexDirection: "column", gap: 12, padding: "0 16px 16px" }}>
                    {/* Project info */}
                    <div style={{ border: "1px solid #eef1f6", borderRadius: 8, padding: 10, background: "#f8fafc", display: "flex", flexDirection: "column", gap: 6 }}>
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                            <span style={{ fontSize: 13, fontWeight: 700, color: "#1c2b3a", flex: 1, minWidth: 0, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                                {project.name}
                            </span>
                            {statusBadge(project.status)}
                        </div>
                        <div style={{ fontSize: 11, color: "#7a8699", display: "flex", flexWrap: "wrap", gap: 4, lineHeight: 1.5 }}>
                            <span>Engine: {project.engine}</span>
                            {project.lvglVersion && <span>· LVGL {project.lvglVersion}</span>}
                            {project.pages != null && <span>· {project.pages} pages</span>}
                            {project.fileSize != null && <span>· {Math.round(project.fileSize / 1024)} KB</span>}
                            {project.folder && <span>· {project.folder}</span>}
                        </div>
                    </div>

                    {/* Device — the bound panel only, unless the user asks for more */}
                    <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                            <Desktop20Regular style={{ fontSize: 15, flexShrink: 0, color: selectedDevice ? "#0078d4" : "#7a8699" }} />
                            <span style={{ fontSize: 12, fontWeight: 600, color: "#1c2b3a", flex: 1, minWidth: 0, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                                {selectedDevice ? (
                                    <>
                                        {selectedDevice.name}
                                        <span style={{ fontWeight: 400, color: "#7a8699" }}>
                                            {" "}· SN {selectedDevice.serialNumber}
                                            {selectedDevice.ip ? ` · ${selectedDevice.ip}` : ""}
                                            {` · ${selectedDevice.online ? "online" : "offline"}`}
                                        </span>
                                    </>
                                ) : (
                                    <span style={{ fontWeight: 400, color: "#7a8699" }}>No device selected</span>
                                )}
                            </span>
                            {devices.length > 0 && (
                                <Button
                                    size="small"
                                    appearance="subtle"
                                    disabled={deploying}
                                    onClick={() => setShowAllDevices((v) => !v)}
                                    style={{ fontSize: 11 }}
                                >
                                    {showAllDevices ? "Done" : "Change"}
                                </Button>
                            )}
                        </div>
                        {loadingDevices ? (
                            <div style={{ display: "flex", alignItems: "center", gap: 8, color: "#7a8699", fontSize: 12, padding: 8 }}>
                                <Spinner size="tiny" /> Loading devices…
                            </div>
                        ) : devices.length === 0 ? (
                            <div style={{ color: "#8b97a8", fontSize: 12, padding: 8 }}>No devices found.</div>
                        ) : showAllDevices || !boundDevice ? (
                            <div className={styles.thinScrollbar} style={{ maxHeight: 200, overflowY: "auto", border: "1px solid #eef1f6", borderRadius: 8 }}>
                                {onlineGroups.map(([building, list]) => (
                                    <div key={building}>
                                        <div style={{ fontSize: 10, fontWeight: 600, color: "#7a8699", textTransform: "uppercase", padding: "8px 10px 2px", letterSpacing: 0.4 }}>
                                            {building}
                                        </div>
                                        {list.map((d) => (
                                            <div
                                                key={d.serialNumber}
                                                onClick={() => setDeviceSerial(d.serialNumber)}
                                                role="button"
                                                tabIndex={0}
                                                onKeyDown={(e) => {
                                                    if (e.key === "Enter" || e.key === " ") setDeviceSerial(d.serialNumber);
                                                }}
                                                style={{
                                                    display: "flex",
                                                    alignItems: "center",
                                                    gap: 8,
                                                    padding: "7px 10px",
                                                    cursor: "pointer",
                                                    background: deviceSerial === d.serialNumber ? "#e8f2fb" : "transparent",
                                                }}
                                            >
                                                <Desktop20Regular style={{ fontSize: 15, color: "#0078d4", flexShrink: 0 }} />
                                                <div style={{ flex: 1, minWidth: 0 }}>
                                                    <div style={{ fontSize: 12, color: "#1c2b3a", fontWeight: 600, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{d.name}</div>
                                                    <div style={{ fontSize: 10, color: "#7a8699" }}>
                                                        SN {d.serialNumber}
                                                        {d.ip ? ` · ${d.ip}` : ""}
                                                    </div>
                                                </div>
                                                {deviceSerial === d.serialNumber && <CheckmarkCircleRegular style={{ color: "#0078d4", flexShrink: 0 }} />}
                                            </div>
                                        ))}
                                    </div>
                                ))}
                                {offlineList.length > 0 && (
                                    <div>
                                        <div
                                            onClick={() => setShowOffline((v) => !v)}
                                            style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 11, color: "#7a8699", padding: "8px 10px", cursor: "pointer", userSelect: "none" }}
                                        >
                                            {showOffline ? <ChevronDownRegular style={{ fontSize: 12 }} /> : <ChevronRightRegular style={{ fontSize: 12 }} />}
                                            Show {offlineList.length} offline
                                        </div>
                                        {showOffline &&
                                            offlineList.map((d) => (
                                                <div
                                                    key={d.serialNumber}
                                                    onClick={() => setDeviceSerial(d.serialNumber)}
                                                    style={{ display: "flex", alignItems: "center", gap: 8, padding: "7px 10px", cursor: "pointer", opacity: 0.75, background: deviceSerial === d.serialNumber ? "#e8f2fb" : "transparent" }}
                                                >
                                                    <Desktop20Regular style={{ fontSize: 15, color: "#9aa5b1", flexShrink: 0 }} />
                                                    <div style={{ flex: 1, minWidth: 0 }}>
                                                        <div style={{ fontSize: 12, color: "#1c2b3a", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{d.name}</div>
                                                        <div style={{ fontSize: 10, color: "#7a8699" }}>SN {d.serialNumber} · offline</div>
                                                    </div>
                                                </div>
                                            ))}
                                    </div>
                                )}
                            </div>
                        ) : null}
                    </div>

                    {/* Deploy button + result */}
                    <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                        <Button
                            appearance="primary"
                            icon={<RocketRegular style={{ fontSize: 14 }} />}
                            onClick={handleDeploy}
                            disabled={deploying || !deviceSerial || (!!rebindTarget && !rebindConfirmed)}
                            style={{ fontWeight: 500, alignSelf: "flex-start", fontSize: 12 }}
                        >
                            {deploying ? "Deploying…" : "Start deployment"}
                        </Button>
                        {rebindTarget && (
                            <div
                                style={{
                                    display: "flex",
                                    flexDirection: "column",
                                    gap: 6,
                                    fontSize: 12,
                                    lineHeight: 1.5,
                                    padding: "8px 10px",
                                    borderRadius: 8,
                                    background: "#fff4ce",
                                    color: "#7a4f01",
                                }}
                            >
                                <span>
                                    <strong>Different device.</strong> This project is bound to SN {project.serialNumber}
                                    {boundDevice ? ` (${boundDevice.name})` : ""}. Deploying to{" "}
                                    <strong>{rebindTarget.name}</strong> (SN {rebindTarget.serialNumber}) moves the binding
                                    to that device.
                                </span>
                                <Checkbox
                                    checked={rebindConfirmed}
                                    onChange={(_, d) => setRebindConfirmed(!!d.checked)}
                                    label={`Bind this project to ${rebindTarget.name} (SN ${rebindTarget.serialNumber}) and deploy`}
                                />
                            </div>
                        )}
                        {deploying && (
                            <div style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12, color: "#4a5a6c" }}>
                                <Spinner size="tiny" /> Exporting screens, pushing to device…
                            </div>
                        )}
                        {result && (
                            <div
                                style={{
                                    display: "flex",
                                    alignItems: "flex-start",
                                    gap: 8,
                                    fontSize: 12,
                                    lineHeight: 1.5,
                                    padding: "8px 10px",
                                    borderRadius: 8,
                                    background: result.success ? "#e9f4ea" : "#fdeeee",
                                    color: result.success ? "#25632d" : "#c50f1f",
                                }}
                            >
                                {result.success ? (
                                    <CheckmarkCircleRegular style={{ fontSize: 15, flexShrink: 0, marginTop: 1 }} />
                                ) : (
                                    <DismissCircleRegular style={{ fontSize: 15, flexShrink: 0, marginTop: 1 }} />
                                )}
                                <span>{result.message}</span>
                            </div>
                        )}
                    </div>

                    {/* Live deployment steps (flat list, same look as the reset drawer) */}
                    {(steps.length > 0 || deploying) && (
                        <div style={{ display: "flex", flexDirection: "column" }}>
                            <div style={{ display: "flex", alignItems: "center", gap: 8, padding: "0 2px 4px" }}>
                                <span style={{ fontSize: 10, fontWeight: 700, letterSpacing: 0.6, textTransform: "uppercase", color: "#7a8699", flex: 1 }}>
                                    Deployment steps
                                </span>
                                {deploying && <Spinner size="extra-tiny" />}
                                <span style={{ fontSize: 11, color: "#7a8699", fontVariantNumeric: "tabular-nums" }}>
                                    {steps.length} step{steps.length === 1 ? "" : "s"}
                                </span>
                            </div>
                            <div className={styles.thinScrollbar} style={{ maxHeight: 190, overflowY: "auto", display: "flex", flexDirection: "column", gap: 4, padding: "2px 2px 0" }}>
                                {steps.length === 0 ? (
                                    <div style={{ fontSize: 12, color: "#7a8699", padding: "2px 0" }}>Starting…</div>
                                ) : (
                                    steps.map((s, i) => (
                                        <div
                                            key={`${s.id}-${i}`}
                                            style={{
                                                display: "flex",
                                                alignItems: "baseline",
                                                gap: 6,
                                                fontSize: 12,
                                                lineHeight: "18px",
                                                color: s.status === "error" ? "#c50f1f" : "#1c2b3a",
                                            }}
                                        >
                                            <span
                                                style={{
                                                    flexShrink: 0,
                                                    width: 14,
                                                    display: "flex",
                                                    justifyContent: "center",
                                                    color:
                                                        s.status === "error"
                                                            ? "#d13438"
                                                            : s.status === "skipped"
                                                                ? "#b8860b"
                                                                : "#2e9b4f",
                                                }}
                                            >
                                                {s.status === "error" ? "✖" : s.status === "skipped" ? "—" : "✔"}
                                            </span>
                                            <span style={{ flex: 1, minWidth: 0 }}>{s.label}</span>
                                            {s.detail && (
                                                <span
                                                    title={s.detail}
                                                    style={{
                                                        color: "#7a8699",
                                                        flexShrink: 0,
                                                        maxWidth: "55%",
                                                        overflow: "hidden",
                                                        textOverflow: "ellipsis",
                                                        whiteSpace: "nowrap",
                                                        fontVariantNumeric: "tabular-nums",
                                                    }}
                                                >
                                                    {s.detail}
                                                </span>
                                            )}
                                        </div>
                                    ))
                                )}
                            </div>
                        </div>
                    )}

                    {/*
                     * Panel UI mode — reported, not offered. It decides whether the
                     * deployed screens are painted at all (`auto` stays on the compiled
                     * UI until a screen set is deployed, which is the usual reason a
                     * successful deploy looks like it did nothing), but the value is a
                     * device setting persisted in the panel's NVS, so the drawer shows
                     * what it read and leaves changing it to the panel itself.
                     */}
                    <div style={{ display: "flex", flexDirection: "column", gap: 4, borderTop: "1px solid #eef1f6", paddingTop: 10 }}>
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                            <span style={{ fontSize: 10, fontWeight: 700, letterSpacing: 0.6, textTransform: "uppercase", color: "#7a8699", flex: 1 }}>
                                Panel UI mode
                            </span>
                            {uiModeBusy && <Spinner size="extra-tiny" />}
                            <span style={{ fontSize: 11, fontWeight: 600, color: "#4a5a6c", fontVariantNumeric: "tabular-nums" }}>
                                {uiMode
                                    ? uiMode.mode === uiMode.ui_mode
                                        ? uiMode.ui_mode
                                        : `${uiMode.mode}→${uiMode.ui_mode}`
                                    : uiModeError
                                      ? "unavailable"
                                      : "—"}
                            </span>
                        </div>
                        <div style={{ fontSize: 11, color: "#7a8699", lineHeight: 1.45 }}>
                            {uiModeNote(uiMode, !!selectedDevice, !!selectedDevice?.online)}
                        </div>
                        {uiModeError && (
                            <div style={{ fontSize: 11, color: "#c50f1f", lineHeight: 1.45 }}>
                                {uiModeError}
                            </div>
                        )}
                    </div>

                    {/* What the device cannot draw — errors block the deploy, warnings do not */}
                    {result?.compatibility && result.compatibility.findings.length > 0 && (
                        <div style={{ borderTop: "1px solid #eef1f6", paddingTop: 10, display: "flex", flexDirection: "column", gap: 6 }}>
                            <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                                <span style={{ color: result.compatibility.errors > 0 ? "#c50f1f" : "#9a6700", flexShrink: 0 }}>
                                    {result.compatibility.errors > 0 ? "✖" : "▲"}
                                </span>
                                <span
                                    style={{
                                        fontSize: 11,
                                        fontWeight: 600,
                                        color: result.compatibility.errors > 0 ? "#c50f1f" : "#9a6700",
                                        flex: 1,
                                    }}
                                >
                                    {result.compatibility.errors > 0
                                        ? `${result.compatibility.errors} problem(s) would break this deploy`
                                        : `${result.compatibility.warnings} warning(s)`}
                                </span>
                                <Button size="small" appearance="subtle" onClick={() => setShowFindings((v) => !v)} style={{ fontSize: 11 }}>
                                    {showFindings ? "Hide" : "Show"}
                                </Button>
                            </div>
                            {showFindings && (
                                <div className={styles.thinScrollbar} style={{ maxHeight: 150, overflowY: "auto" }}>
                                    {result.compatibility.findings.slice(0, 20).map((f, i) => (
                                        <div key={`${f.code}-${i}`} style={{ fontSize: 12, display: "flex", gap: 6, padding: "2px 0", lineHeight: "18px" }}>
                                            <span style={{ color: f.level === "error" ? "#c50f1f" : "#9a6700", flexShrink: 0, width: 12 }}>
                                                {f.level === "error" ? "✖" : "▲"}
                                            </span>
                                            <span style={{ minWidth: 0 }}>
                                                <strong>{f.screen}</strong>
                                                {f.widget ? ` · ${f.widget}` : ""} — {f.message}
                                            </span>
                                        </div>
                                    ))}
                                    {result.compatibility.findings.length > 20 && (
                                        <div style={{ fontSize: 12, color: "#7a8699" }}>
                                            … and {result.compatibility.findings.length - 20} more
                                        </div>
                                    )}
                                </div>
                            )}
                        </div>
                    )}

                    {/* Deploy log — folded by default; the two newest runs, the rest one click further */}
                    <div style={{ borderTop: "1px solid #eef1f6", paddingTop: 10 }}>
                        <div
                            role="button"
                            tabIndex={0}
                            onClick={() => setLogOpen((v) => !v)}
                            onKeyDown={(e) => {
                                if (e.key === "Enter" || e.key === " ") setLogOpen((v) => !v);
                            }}
                            style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer", userSelect: "none" }}
                        >
                            <span style={{ fontSize: 10, fontWeight: 700, letterSpacing: 0.6, textTransform: "uppercase", color: "#7a8699", flex: 1 }}>
                                Deploy log
                            </span>
                            {logs.length > 0 && (
                                <Tooltip content="Latest deploy first" relationship="label">
                                    <span style={{ fontSize: 11, color: "#7a8699" }}>{logs.length} entries</span>
                                </Tooltip>
                            )}
                            {logOpen ? (
                                <ChevronDownRegular style={{ fontSize: 12, color: "#7a8699", flexShrink: 0 }} />
                            ) : (
                                <ChevronRightRegular style={{ fontSize: 12, color: "#7a8699", flexShrink: 0 }} />
                            )}
                        </div>
                        {logOpen && (
                            <div style={{ marginTop: 4 }}>
                                {logs.length === 0 ? (
                                    <div style={{ color: "#8b97a8", fontSize: 12, padding: "4px 2px" }}>No deploys yet.</div>
                                ) : (
                                    <>
                                        {(showAllLogs ? logs : logs.slice(0, 2)).map((log, i) => (
                                            <DeployLogRow
                                                key={log.id}
                                                log={log}
                                                open={expandedLog === i}
                                                onToggle={() => setExpandedLog(expandedLog === i ? null : i)}
                                            />
                                        ))}
                                        {logs.length > 2 && (
                                            <div
                                                role="button"
                                                tabIndex={0}
                                                onClick={() => setShowAllLogs((v) => !v)}
                                                onKeyDown={(e) => {
                                                    if (e.key === "Enter" || e.key === " ") setShowAllLogs((v) => !v);
                                                }}
                                                style={{
                                                    display: "flex",
                                                    alignItems: "center",
                                                    gap: 4,
                                                    fontSize: 11,
                                                    fontWeight: 600,
                                                    color: "#7a8699",
                                                    padding: "6px 2px 2px",
                                                    cursor: "pointer",
                                                    userSelect: "none",
                                                }}
                                            >
                                                {showAllLogs ? <ChevronDownRegular style={{ fontSize: 11 }} /> : <ChevronRightRegular style={{ fontSize: 11 }} />}
                                                {showAllLogs ? "Show less" : `Show ${logs.length - 2} older`}
                                            </div>
                                        )}
                                    </>
                                )}
                            </div>
                        )}
                    </div>

                    {/*
                     * Cross-link to the sibling *Reset Device UI* drawer: a factory reset
                     * is the one thing a deploy cannot undo, so it lives next to it.
                     */}
                    {onOpenReset && (
                        <div style={{ borderTop: "1px solid #eef1f6", paddingTop: 10, display: "flex", alignItems: "center", gap: 6 }}>
                            <span style={{ fontSize: 12, color: "#7a8699", flex: 1 }}>
                                Need to start over with the device's factory UI?
                            </span>
                            <Button
                                size="small"
                                appearance="subtle"
                                icon={<ArrowResetRegular style={{ fontSize: 13 }} />}
                                onClick={onOpenReset}
                                style={{ fontSize: 12 }}
                            >
                                Reset Device UI
                            </Button>
                        </div>
                    )}
                </DrawerBody>
            </Drawer>
        </FluentProvider>
    );
};

export default DeployDeviceDrawer;
