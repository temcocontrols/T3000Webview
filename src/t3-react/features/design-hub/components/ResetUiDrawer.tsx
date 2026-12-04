/**
 * ResetUiDrawer — "Reset Device UI" (Fluent UI drawer), the sibling of the Deploy drawer.
 *
 * A factory reset is the one device operation a deploy cannot undo, so it gets
 * its own drawer with its own warning instead of a button inside Deploy:
 *
 *   1. pick the device (same grouped list as Deploy) + read what it holds now
 *   2. an amber warning panel that states all three consequences — the device's
 *      UI is lost, the studio side is reset too (the project is re-imported from
 *      the device), and the device rewrites flash
 *   3. one destructive button that asks **inline** ("Reset the UI on …?")
 *   4. the run: steps stream in, the elapsed time ticks
 *   5. after success the service has already verified the device, invalidated the
 *      deploy baseline and re-imported the device UI — the drawer says so and
 *      offers to reopen the project
 *
 * Everything is delegated to `resetService.resetDeviceUi()`; this file is UI only.
 */
import React, { useEffect, useMemo, useState } from "react";
import {
    Button,
    Drawer,
    DrawerBody,
    DrawerHeader,
    DrawerHeaderTitle,
    FluentProvider,
    Spinner,
    Tab,
    TabList,
    webLightTheme,
} from "@fluentui/react-components";
import {
    ArrowClockwiseRegular,
    ArrowDownloadRegular,
    ArrowResetRegular,
    BuildingFactoryRegular,
    CheckmarkCircleRegular,
    ChevronDownRegular,
    ChevronRightRegular,
    Desktop20Regular,
    DismissCircleRegular,
    DismissRegular,
    WarningRegular,
} from "@fluentui/react-icons";
import type { DeployStepInfo } from "../types";
import { DeployDevice as DeployDeviceType, DeployTarget, fetchDeployDevices } from "../services/deployService";
import {
    parseImportLogStep,
    reloadUiFromDevice,
    resetDeviceUi,
    type ReloadUiResult,
    type ResetDeviceResult,
} from "../services/resetService";
import type { DeployProjectInfo } from "./DeployDeviceDrawer";
import { deviceClient } from "project-editor/build/device-rest-client";
import styles from "../pages/DesignHubPage.module.css";

interface Props {
    open: boolean;
    onClose: () => void;
    project: DeployProjectInfo;
    /** EEZ project file path; derived from project.folder when omitted. */
    filePath?: string;
    /** Called after a successful reset (host-side refresh). */
    onResetDone?: (result: ResetDeviceResult) => void;
}

/** What the picked device holds right now (read once per selection). */
interface DeviceInventory {
    loading: boolean;
    error?: string;
    screens?: number;
    images?: number;
    lvglVersion?: string;
}

const panelStyle: React.CSSProperties = {
    border: "1px solid #eef1f6",
    borderRadius: 8,
    padding: 10,
    background: "#f8fafc",
    display: "flex",
    flexDirection: "column",
    gap: 6,
};

const stepMark = (status: DeployStepInfo["status"]) => (status === "error" ? "✖" : status === "skipped" ? "—" : "✔");
const stepColor = (status: DeployStepInfo["status"]) =>
    status === "error" ? "#d13438" : status === "skipped" ? "#b8860b" : "#2e9b4f";

/**
 * The reload plan, keyed by the step number `device-import.ts` logs (`✔ Step 4.5 — …`).
 * Keeping the numbers as keys means the drawer can map a log line straight onto a row without
 * duplicating the pipeline's wording.
 */
const RELOAD_STEP_LABELS: Record<string, string> = {
    "0": "Prepared the project folder",
    "1": "Connected to the device",
    "2": "Read the device's screen list",
    "3": "Copied the screens",
    "4": "Rebuilt the project",
    "4.5": "Copied the images",
    "4.6": "Generated the parameter grids",
    "5": "Saved the project",
    "5.5": "Updated the deploy baseline",
};

/** Fluent makes every button label semibold; the drawer's copy reads better without it. */
const plainText: React.CSSProperties = { fontWeight: 400 };

/** One row of a step plan (`{ id, label }`), plus the detail shown while that step is running. */
interface StepPlanEntry {
    id: string;
    label: string;
    activeDetail?: string;
}

/**
 * The step checklist, shared by both tabs.
 *
 * Every step is listed greyed out from the start, so the plan is visible before it runs and each row
 * fills in as its step completes. Deliberately no card chrome — the rows read as a checklist, and
 * once the run is over they scroll inside a fixed height instead of pushing the drawer.
 */
const StepRows: React.FC<{
    plan: StepPlanEntry[];
    steps: DeployStepInfo[];
    running: boolean;
    finished: boolean;
    elapsed?: number;
}> = ({ plan, steps, running, finished, elapsed }) => {
    const stepById = useMemo(() => {
        const map = new Map<string, DeployStepInfo>();
        for (const s of steps) {
            map.set(s.id, s);
        }
        return map;
    }, [steps]);

    const progressDone = plan.filter((p) => !!stepById.get(p.id)).length;
    const activeIndex = running ? plan.findIndex((p) => !stepById.has(p.id)) : -1;
    const extraSteps = steps.filter((s) => !plan.some((p) => p.id === s.id));

    return (
        <div style={{ display: "flex", flexDirection: "column" }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8, padding: "0 2px 4px" }}>
                <span style={{ fontSize: 10, fontWeight: 600, letterSpacing: 0.6, textTransform: "uppercase", color: "#7a8699", flex: 1 }}>
                    Steps
                </span>
                {running && <Spinner size="extra-tiny" />}
                <span style={{ fontSize: 11, color: "#7a8699", fontVariantNumeric: "tabular-nums" }}>
                    {progressDone}/{plan.length}
                    {running || finished ? ` · ${elapsed ?? 0}s` : ""}
                </span>
            </div>
            {running && (
                <div style={{ height: 2, borderRadius: 1, background: "#eef1f6", overflow: "hidden", marginBottom: 6 }}>
                    <div
                        style={{
                            height: 2,
                            width: `${Math.round((progressDone / plan.length) * 100)}%`,
                            background: "#0078d4",
                            transition: "width .3s ease",
                        }}
                    />
                </div>
            )}
            <div
                className={finished ? styles.thinScrollbar : undefined}
                style={{
                    display: "flex",
                    flexDirection: "column",
                    gap: 4,
                    padding: "2px 2px 0",
                    maxHeight: finished ? 232 : undefined,
                    overflowY: finished ? "auto" : "visible",
                    scrollbarGutter: "stable",
                }}
            >
                {plan.map((entry, i) => {
                    const step = stepById.get(entry.id);
                    const isActive = running && i === activeIndex;
                    const missing = !step && !isActive;
                    const detail =
                        step?.detail ??
                        (isActive
                            ? entry.activeDetail ?? "working…"
                            : finished && missing
                              ? "not run"
                              : undefined);
                    const markColor = step ? stepColor(step.status) : isActive ? "#0078d4" : "#c3cad4";
                    const textColor = step
                        ? step.status === "error"
                            ? "#c50f1f"
                            : "#1c2b3a"
                        : isActive
                          ? "#1c2b3a"
                          : "#8a94a6";
                    return (
                        <div key={entry.id} style={{ display: "flex", alignItems: "baseline", gap: 6, fontSize: 12, color: textColor, lineHeight: "18px" }}>
                            <span style={{ width: 14, flexShrink: 0, display: "flex", justifyContent: "center", color: markColor }}>
                                {step ? stepMark(step.status) : isActive ? <Spinner size="extra-tiny" /> : finished ? "—" : "○"}
                            </span>
                            <span style={{ flex: 1, minWidth: 0, fontWeight: isActive ? 600 : 400 }}>{step?.label ?? entry.label}</span>
                            {detail && (
                                <span
                                    title={detail}
                                    style={{
                                        flexShrink: 0,
                                        maxWidth: "55%",
                                        overflow: "hidden",
                                        textOverflow: "ellipsis",
                                        whiteSpace: "nowrap",
                                        fontVariantNumeric: "tabular-nums",
                                        color: step?.status === "error" ? "#c50f1f" : "#7a8699",
                                    }}
                                >
                                    {detail}
                                </span>
                            )}
                        </div>
                    );
                })}
                {extraSteps.map((s, i) => (
                    <div key={`${s.id}-${i}`} style={{ display: "flex", alignItems: "baseline", gap: 6, fontSize: 12, lineHeight: "18px", color: s.status === "error" ? "#c50f1f" : "#1c2b3a" }}>
                        <span style={{ width: 14, flexShrink: 0, display: "flex", justifyContent: "center", color: stepColor(s.status) }}>
                            {stepMark(s.status)}
                        </span>
                        <span style={{ flex: 1, minWidth: 0 }}>{s.label}</span>
                        {s.detail && (
                            <span style={{ color: "#7a8699", flexShrink: 0, maxWidth: "55%", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                                {s.detail}
                            </span>
                        )}
                    </div>
                ))}
            </div>
        </div>
    );
};

export type DrawerMode = "reload" | "factory";

export const ResetUiDrawer: React.FC<Props> = ({ open, onClose, project, filePath, onResetDone }) => {
    /*
     * One tab per action: the two restores are different operations on the same device, so showing
     * them side by side made the user choose between two cards that both said "put the UI back". A
     * tab makes "which one am I about to run" explicit, and gives each one the whole body (the factory
     * reset needs it for the warning + step list; the reload needs it for the result card).
     *
     * Opens on the factory reset (user choice): it is the one that changes the device, so it should be
     * visible first rather than hidden behind a tab.
     */
    const [mode, setMode] = useState<DrawerMode>("factory");
    const [devices, setDevices] = useState<DeployDeviceType[]>([]);
    const [loadingDevices, setLoadingDevices] = useState(false);
    const [deviceSerial, setDeviceSerial] = useState<number | "">("");
    const [showOffline, setShowOffline] = useState(false);
    const [inventory, setInventory] = useState<DeviceInventory>({ loading: false });
    /** Bumped by the Device panel's *Re-check* to re-read the inventory. */
    const [inventoryTick, setInventoryTick] = useState(0);

    const [confirming, setConfirming] = useState(false);
    const [running, setRunning] = useState(false);
    const [elapsed, setElapsed] = useState(0);
    const [steps, setSteps] = useState<DeployStepInfo[]>([]);
    const [result, setResult] = useState<ResetDeviceResult | null>(null);
    /** "Reload from device" runs on its own — it never writes to the device. */
    const [reloading, setReloading] = useState(false);
    const [reloadResult, setReloadResult] = useState<ReloadUiResult | null>(null);
    const [reloadSteps, setReloadSteps] = useState<DeployStepInfo[]>([]);
    const [reloadElapsed, setReloadElapsed] = useState(0);

    /*
     * A run outlives a tab switch — its progress belongs to the tab that started it, so follow it
     * instead of leaving the user on a tab whose button now looks idle while the device is working.
     */
    useEffect(() => {
        if (running) {
            setMode("factory");
        }
    }, [running]);
    useEffect(() => {
        if (reloading) {
            setMode("reload");
        }
    }, [reloading]);

    /** The project file this reset belongs to (hub drawers pass no path). */
    const projectFilePath =
        filePath ?? (project.folder ? `project/${project.folder}/${project.folder}.eez-project` : undefined);

    useEffect(() => {
        if (!open) {
            return;
        }
        setConfirming(false);
        setRunning(false);
        setElapsed(0);
        setSteps([]);
        setResult(null);
        setInventory({ loading: false });
        setLoadingDevices(true);
        setDeviceSerial("");
        setShowAllDevices(false);
        setShowDetails(false);
        fetchDeployDevices()
            .then((list) => {
                setDevices(list);
                if (project.serialNumber && list.some((d) => d.serialNumber === project.serialNumber)) {
                    setDeviceSerial(project.serialNumber);
                }
            })
            .finally(() => setLoadingDevices(false));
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

    const selected = devices.find((d) => d.serialNumber === deviceSerial);

    /** The panel this project is bound to (the drawer preselects it for the same reason). */
    const boundDevice = useMemo(
        () => devices.find((d) => d.serialNumber === project.serialNumber),
        [devices, project.serialNumber]
    );

    /**
     * A bound project starts with ONLY its own panel listed. The reset rewrites
     * this project from the device it resets, so choosing a different panel is a
     * deliberate step — never something a stray click in a long device list can
     * decide.
     */
    const [showAllDevices, setShowAllDevices] = useState(false);
    /** The amber paragraph is long; it lives behind *Details*. */
    const [showDetails, setShowDetails] = useState(false);

    /**
     * The steps a reset runs, in order. Rendered greyed-out as soon as the drawer
     * opens so the user can see what is coming, and filled in as each step
     * arrives — the list never grows, so the panel does not jump under the
     * pointer mid-run. Ids match what `resetService` emits (`import:N` are the
     * import's own ✔ lines, forwarded in order).
     */
    const RESET_STEPS: StepPlanEntry[] = [
        { id: "connect", label: "Connected to the device" },
        { id: "inventory", label: "Read the device's UI inventory" },
        { id: "reset", label: "Restored the firmware's factory UI", activeDetail: "writing flash — this can take 10–20 s" },
        { id: "verify", label: "Verified the device's UI" },
        { id: "baseline", label: "Invalidated the deploy baseline" },
        { id: "import:1", label: "Step 0 — Project folder ready" },
        { id: "import:2", label: "Step 1 — Connected via REST" },
        { id: "import:3", label: "Step 2 — Device summary" },
        { id: "import:4", label: "Step 3 — Loaded screens" },
        { id: "import:5", label: "Step 4 — Project built" },
        { id: "import:6", label: "Step 4.5 — Images ready" },
        { id: "import:7", label: "Step 4.6 — Parameter grids ready" },
        { id: "import:8", label: "Step 5 — Project saved" },
        { id: "import:9", label: "Step 5.5 — Deploy baseline seeded" },
        { id: "import", label: "Re-imported the device UI into this project" },
    ];

    /**
     * The reload plan — one row per `device-import` ✔ line (see `RELOAD_STEP_LABELS`), so the tab
     * shows the same kind of checklist as the factory reset instead of a bare spinner.
     */
    const RELOAD_STEPS: StepPlanEntry[] = Object.entries(RELOAD_STEP_LABELS).map(([id, label]) => ({
        id: `import:${id}`,
        label,
        activeDetail: id === "3" ? "reading every screen — this can take a few seconds" : undefined,
    }));

    /** The run is over — any row still empty never ran. */
    const finished = !!result;

    // Inventory of the picked device — what a reset would erase.
    useEffect(() => {
        if (!open || !selected?.ip) {
            setInventory({ loading: false });
            return;
        }
        let cancelled = false;
        setInventory({ loading: true });
        (async () => {
            try {
                const connection = await deviceClient.connect(selected.ip!, selected.panelId, selected.serialNumber);
                if (connection.error) {
                    throw new Error(connection.error);
                }
                const info = await deviceClient.getDeviceInfo();
                if (!cancelled) {
                    setInventory({
                        loading: false,
                        screens: info.screen_count,
                        images: info.image_count,
                        lvglVersion: info.lvgl_version,
                    });
                }
            } catch (e: any) {
                if (!cancelled) {
                    setInventory({ loading: false, error: e?.message || String(e) });
                }
            }
        })();
        return () => {
            cancelled = true;
        };
    }, [open, selected?.serialNumber, selected?.ip, inventoryTick]);

    // Elapsed-seconds ticker while a reset runs (the device reports no progress).
    useEffect(() => {
        if (!running) {
            return;
        }
        const started = Date.now();
        const timer = window.setInterval(() => setElapsed(Math.round((Date.now() - started) / 1000)), 500);
        return () => window.clearInterval(timer);
    }, [running]);

    /**
     * **Reload from device** — read the device's screens into this project, leaving the device
     * alone. Nothing to confirm beyond its own button: it cannot damage the device, and the only
     * thing it overwrites is this project's UI, which is the whole point. The editor still holds
     * the OLD project in memory afterwards, so the result card offers to reopen it (same as the
     * factory reset's).
     *
     * The import's own `✔` lines are turned into the same step checklist the factory reset uses.
     */
    const handleReloadFromDevice = async () => {
        if (!selected || !selected.ip || reloading) {
            return;
        }
        setReloadResult(null);
        setReloadSteps([]);
        setReloading(true);
        const started = Date.now();
        let failed: string | undefined;
        try {
            const res = await reloadUiFromDevice({
                filePath: projectFilePath,
                device: {
                    serialNumber: selected.serialNumber,
                    deviceName: selected.name,
                    ip: selected.ip,
                    panelId: selected.panelId,
                    building: selected.building,
                },
                onLog: (line) => {
                    const parsed = parseImportLogStep(line);
                    if (!parsed) {
                        return;
                    }
                    setReloadSteps((prev) => [
                        ...prev,
                        {
                            id: `import:${parsed.id}`,
                            label: RELOAD_STEP_LABELS[parsed.id] ?? `Step ${parsed.id}`,
                            detail: parsed.detail,
                            status: "done",
                        },
                    ]);
                },
            });
            failed = res.success ? undefined : res.message;
            setReloadResult(res);
        } catch (e: any) {
            const message = e?.message || String(e);
            failed = message;
            setReloadResult({ success: false, message });
        } finally {
            if (failed) {
                setReloadSteps((prev) => [
                    ...prev,
                    { id: "error", label: "Reload stopped", detail: failed, status: "error" },
                ]);
            }
            setReloadElapsed(Math.round((Date.now() - started) / 1000));
            setReloading(false);
        }
    };

    const handleReset = async () => {
        if (!selected) {
            return;
        }
        const target: DeployTarget = {
            serialNumber: selected.serialNumber,
            deviceName: selected.name,
            ip: selected.ip,
            panelId: selected.panelId,
            building: selected.building,
        };
        setConfirming(false);
        setRunning(true);
        setSteps([]);
        setResult(null);
        try {
            const res = await resetDeviceUi({
                hubProject: project as any,
                filePath: projectFilePath,
                device: target,
                onStep: (step) => setSteps((prev) => [...prev, step]),
            });
            setResult(res);
            onResetDone?.(res);
        } catch (e: any) {
            setResult({ success: false, message: e?.message || String(e), steps });
        } finally {
            setRunning(false);
        }
    };

    /**
     * One device row.
     *
     * **Full width minus a scrollbar gutter** (user-reported): the list scrolls (16
     * devices, 190 px), so a `100%` row ran under its vertical scrollbar and the active
     * row's border looked clipped. The reserve is on the row rather than on the list,
     * so it holds whether the pane uses a classic scrollbar (which eats layout width)
     * or an overlay one (which does not).
     *
     * The building is left out of the grouped rows because the group header already
     * names it (`showDetail` is for the flat offline list, where nothing else does).
     */
    const deviceRow = (d: DeployDeviceType, selectable: boolean, showDetail = false) => {
        const active = d.serialNumber === deviceSerial;
        return (
            <div
                key={d.serialNumber}
                role="button"
                aria-disabled={!selectable}
                onClick={() => selectable && !running && setDeviceSerial(d.serialNumber)}
                style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 6,
                    width: "calc(100% - 12px)",
                    boxSizing: "border-box",
                    padding: "4px 8px",
                    marginBottom: 2,
                    borderRadius: 6,
                    cursor: selectable ? "pointer" : "default",
                    background: active ? "#e8f2fb" : "transparent",
                    border: active ? "1px solid #0078d4" : "1px solid transparent",
                    opacity: selectable ? 1 : 0.55,
                }}
            >
                <Desktop20Regular style={{ fontSize: 14, flexShrink: 0, color: active ? "#0078d4" : "#7a8699" }} />
                <span style={{ flex: 1, minWidth: 0, fontSize: 11, color: "#1c2b3a", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                    {d.name}
                    {showDetail && d.detail ? <span style={{ color: "#7a8699" }}> · {d.detail}</span> : null}
                </span>
                <span style={{ fontSize: 10, color: "#7a8699", flexShrink: 0 }}>SN {d.serialNumber}</span>
                {/*
                 * A dot instead of “● Online”: the picker is narrow, so every pixel
                 * the status word took came out of the device's name.
                 */}
                <span
                    title={d.online ? "Online" : "Offline"}
                    aria-label={d.online ? "Online" : "Offline"}
                    style={{
                        width: 7,
                        height: 7,
                        borderRadius: "50%",
                        flexShrink: 0,
                        background: d.online ? "#2e9b4f" : "#c8cfd8",
                    }}
                />
            </div>
        );
    };

    return (
        <FluentProvider theme={webLightTheme}>
            <Drawer open={open} onOpenChange={(_, d) => !d.open && onClose()} position="end" type="overlay" size="medium">
                <DrawerHeader style={{ paddingLeft: 15, paddingTop: 10 }}>
                    <DrawerHeaderTitle
                        style={{ fontSize: 18 }}
                        action={<Button appearance="subtle" icon={<DismissRegular />} onClick={onClose} aria-label="Close" style={plainText} />}
                    >
                        <span style={{ fontSize: 14 }}>Device UI</span>
                    </DrawerHeaderTitle>
                </DrawerHeader>

                <DrawerBody className={styles.thinScrollbar} style={{ display: "flex", flexDirection: "column", gap: 12, padding: "0 16px 16px" }}>
                    {/* ── Device (one line: what a reset would hit) ───────────── */}
                    <div style={panelStyle}>
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                            <Desktop20Regular style={{ fontSize: 15, flexShrink: 0, color: selected ? "#0078d4" : "#7a8699" }} />
                            <span style={{ fontSize: 12, fontWeight: 600, color: "#1c2b3a", flex: 1, minWidth: 0, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                                {selected ? (
                                    <>
                                        {selected.name}
                                        <span style={{ fontWeight: 400, color: "#7a8699" }}>
                                            {" "}· SN {selected.serialNumber}
                                            {selected.ip ? ` · ${selected.ip}` : ""}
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
                                    disabled={running}
                                    onClick={() => setShowAllDevices((v) => !v)}
                                    style={{ fontSize: 11, ...plainText }}
                                >
                                    {showAllDevices ? "Done" : "Change"}
                                </Button>
                            )}
                        </div>

                        {loadingDevices ? (
                            <Spinner size="tiny" label="Loading devices…" />
                        ) : devices.length === 0 ? (
                            <div style={{ fontSize: 12, color: "#7a8699" }}>No devices found.</div>
                        ) : showAllDevices || !boundDevice ? (
                            <div
                                className={styles.thinScrollbar}
                                style={{ maxHeight: 190, overflowY: "auto", scrollbarGutter: "stable" }}
                            >
                                {onlineGroups.map(([building, list]) => (
                                    <div key={building}>
                                        <div style={{ fontSize: 11, fontWeight: 600, color: "#7a8699", padding: "4px 8px" }}>
                                            {building}
                                        </div>
                                        {list.map((d) => deviceRow(d, true))}
                                    </div>
                                ))}
                                {offlineList.length > 0 && (
                                    <div>
                                        <div
                                            role="button"
                                            onClick={() => setShowOffline(!showOffline)}
                                            style={{ display: "flex", alignItems: "center", gap: 4, fontSize: 11, fontWeight: 600, color: "#7a8699", padding: "6px 8px", cursor: "pointer" }}
                                        >
                                            {showOffline ? <ChevronDownRegular style={{ fontSize: 11 }} /> : <ChevronRightRegular style={{ fontSize: 11 }} />}
                                            Show {offlineList.length} offline
                                        </div>
                                        {showOffline && offlineList.map((d) => deviceRow(d, false, true))}
                                    </div>
                                )}
                            </div>
                        ) : null}

                        <div style={{ fontSize: 11, color: inventory.error ? "#c50f1f" : "#7a8699", display: "flex", alignItems: "center", gap: 6 }}>
                            {inventory.loading ? (
                                <Spinner size="extra-tiny" />
                            ) : null}
                            <span style={{ flex: 1, minWidth: 0, lineHeight: 1.5 }}>
                                {inventory.error
                                    ? inventory.error
                                    : selected
                                        ? inventory.screens != null
                                            ? `${inventory.screens} screens · ${inventory.images ?? 0} images${inventory.lvglVersion ? ` · LVGL ${inventory.lvglVersion}` : ""}`
                                            : selected.ip
                                                ? "Reading the device…"
                                                : "This device has no IP address on record."
                                        : "Pick the device you want to reset."}
                            </span>
                            {/*
                             * A failed read is not a dead end — a device that was just
                             * powered on is the normal cause, so offer the re-read.
                             */}
                            {inventory.error && (
                                <Button size="small" appearance="secondary" style={{ fontSize: 11, flexShrink: 0, ...plainText }} onClick={() => setInventoryTick((t) => t + 1)}>
                                    Re-check
                                </Button>
                            )}
                        </div>
                    </div>

                    {/* ── Two actions, one visible at a time: the tab says which one you are on ── */}
                    <TabList
                        selectedValue={mode}
                        onTabSelect={(_, data) => setMode(data.value as DrawerMode)}
                        size="small"
                    >
                        <Tab value="reload" icon={<ArrowDownloadRegular />}>
                            <span style={plainText}>Reload from device</span>
                        </Tab>
                        <Tab value="factory" icon={<BuildingFactoryRegular />}>
                            <span style={plainText}>Restore factory screens</span>
                        </Tab>
                    </TabList>

                    {/* ── Reload from device (reads the device; never writes to it) ── */}
                    {mode === "reload" && (
                        <div style={{ ...panelStyle, gap: 10 }}>
                            <ol style={{ margin: 0, paddingLeft: 16, fontSize: 11, color: "#4a5a6a", lineHeight: 1.7 }}>
                                <li>
                                    Copies the screens and images from{" "}
                                    {selected ? <b>{selected.name}</b> : "the device"} into this
                                    project, replacing the ones here.
                                </li>
                                <li>Nothing is written to the device — it keeps running what it has.</li>
                                <li>Use it when the device is the one to trust. Reopen the project afterwards.</li>
                            </ol>
                            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                                <Button
                                    appearance="primary"
                                    icon={
                                        reloading ? (
                                            <Spinner size="extra-tiny" />
                                        ) : (
                                            <ArrowDownloadRegular style={{ fontSize: 13 }} />
                                        )
                                    }
                                    disabled={!selected || !selected.ip || reloading || running}
                                    onClick={handleReloadFromDevice}
                                    style={{ fontSize: 12, ...plainText }}
                                >
                                    {reloading ? "Reloading…" : "Reload from device"}
                                </Button>
                                {selected && (
                                    <span style={{ fontSize: 11, color: "#7a8699" }}>
                                        {selected.name} · SN {selected.serialNumber}
                                        {selected.ip ? ` · ${selected.ip}` : ""}
                                    </span>
                                )}
                            </div>
                            {reloadResult && (
                                <div
                                    style={{
                                        display: "flex",
                                        alignItems: "center",
                                        gap: 8,
                                        padding: "6px 8px",
                                        borderRadius: 6,
                                        background: reloadResult.success ? "#f2f9f3" : "#fdf3f4",
                                        border: `1px solid ${reloadResult.success ? "#cfe6d3" : "#f3c6ca"}`,
                                    }}
                                >
                                    {reloadResult.success ? (
                                        <CheckmarkCircleRegular style={{ fontSize: 14, color: "#2e9b4f", flexShrink: 0 }} />
                                    ) : (
                                        <DismissCircleRegular style={{ fontSize: 14, color: "#d13438", flexShrink: 0 }} />
                                    )}
                                    <span
                                        style={{
                                            fontSize: 11,
                                            flex: 1,
                                            minWidth: 0,
                                            lineHeight: 1.5,
                                            color: reloadResult.success ? "#25632d" : "#c50f1f",
                                        }}
                                    >
                                        {reloadResult.message}
                                    </span>
                                    {reloadResult.success && projectFilePath && (
                                        <Button
                                            size="small"
                                            appearance="secondary"
                                            icon={<ArrowClockwiseRegular style={{ fontSize: 13 }} />}
                                            onClick={() => window.location.reload()}
                                            style={{ fontSize: 12, flexShrink: 0, ...plainText }}
                                        >
                                            Reopen project
                                        </Button>
                                    )}
                                </div>
                            )}
                        </div>
                    )}

                    {/*
                     * Same checklist as the factory tab, visible BEFORE the run: every step is listed
                     * greyed out from the start, so the plan is known up front and each row fills in as
                     * the import reports it.
                     */}
                    {mode === "reload" && (
                        <StepRows
                            plan={RELOAD_STEPS}
                            steps={reloadSteps}
                            running={reloading}
                            finished={!!reloadResult}
                            elapsed={reloadElapsed}
                        />
                    )}

                    {/* ── Restore factory screens (two lines; the long version is behind Details) ── */}
                    {mode === "factory" && (
                        <>
                    <div style={{ ...panelStyle, background: "#fff8e6", border: "1px solid #f2d99b", gap: 2 }}>
                        <div style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 12, fontWeight: 700, color: "#8a5a00" }}>
                            <WarningRegular style={{ fontSize: 14, flexShrink: 0 }} />
                            <span style={{ flex: 1, minWidth: 0 }}>Restore factory screens — erases all screens and images on this device</span>
                            <span
                                role="button"
                                onClick={() => setShowDetails((v) => !v)}
                                style={{ display: "flex", alignItems: "center", gap: 2, fontSize: 11, fontWeight: 600, color: "#8a5a00", cursor: "pointer", flexShrink: 0 }}
                            >
                                {showDetails ? <ChevronDownRegular style={{ fontSize: 11 }} /> : <ChevronRightRegular style={{ fontSize: 11 }} />}
                                Details
                            </span>
                        </div>
                        <div style={{ fontSize: 11, color: "#6b4a00", lineHeight: 1.6, paddingLeft: 20 }}>
                            {selected ? (
                                <>
                                    Erases every screen and image on <b>{selected.name}</b> and
                                    restores the ones built into its firmware
                                    {inventory.screens != null ? ` (${inventory.screens} screens · ${inventory.images ?? 0} images today)` : ""}.
                                    This project is then replaced with those screens.
                                </>
                            ) : (
                                <>Erases every screen and image on the picked device, restores the ones built into its firmware, and replaces this project with those screens.</>
                            )}
                        </div>
                        {showDetails && (
                            <ul style={{ margin: "4px 0 0", paddingLeft: 38, fontSize: 11, color: "#6b4a00", lineHeight: 1.7 }}>
                                <li>The device's current UI is lost — it cannot be undone on the device.</li>
                                <li>
                                    This PC's project is <b>not deleted</b>, but the studio side is reset too: the device UI is
                                    re-imported afterwards and replaces this project's screens with the factory ones.
                                </li>
                                <li>The device rewrites its flash — don't power it off during the reset.</li>
                            </ul>
                        )}
                    </div>

                    {/* ── Action: inline confirm ─────────────────────────────── */}
                    {!confirming ? (
                        <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                            <Button
                                appearance="primary"
                                icon={<ArrowResetRegular style={{ fontSize: 13 }} />}
                                /*
                                 * Enabled as long as a device with an address is picked —
                                 * deliberately NOT gated on the inventory probe. That probe
                                 * can fail for reasons that do not stop the reset (a
                                 * momentarily unavailable proxy, a device that is reachable
                                 * for the reset call but slow for `device/info`), and a
                                 * disabled button with no way forward is worse than an error
                                 * the run reports honestly.
                                 */
                                disabled={!selected || !selected.ip || running}
                                onClick={() => setConfirming(true)}
                                style={{ fontSize: 12, ...plainText }}
                            >
                                {running ? "Restoring…" : "Restore factory screens"}
                            </Button>
                            {selected && (
                                <span style={{ fontSize: 11, color: "#7a8699" }}>
                                    {selected.name} · SN {selected.serialNumber}
                                    {selected.ip ? ` · ${selected.ip}` : ""}
                                </span>
                            )}
                            <span style={{ marginLeft: "auto", fontSize: 11, color: "#7a8699", flexShrink: 0, fontVariantNumeric: "tabular-nums" }}>
                                {running || result ? `${RESET_STEPS.filter((p) => steps.some((s) => s.id === p.id)).length}/${RESET_STEPS.length} · ${elapsed}s` : ""}
                            </span>
                        </div>
                    ) : (
                        /*
                         * The confirm step, as its own little panel: the question on one
                         * line, the two answers under it, so the pair reads as a decision
                         * and not as a row of chips that happens to wrap.
                         */
                        <div
                            style={{
                                border: "1px solid #f2d99b",
                                borderRadius: 8,
                                padding: 10,
                                background: "#fffdf5",
                                display: "flex",
                                flexDirection: "column",
                                gap: 8,
                            }}
                        >
                            <span style={{ fontSize: 12, color: "#6b4a00" }}>
                                Restore the factory screens on <b>{selected?.name}</b> (SN {selected?.serialNumber})?
                            </span>
                            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                                {/* Solid red = the destructive choice; the quiet one is Cancel. */}
                                <Button
                                    appearance="primary"
                                    icon={<ArrowResetRegular style={{ fontSize: 13 }} />}
                                    disabled={running}
                                    onClick={handleReset}
                                    style={{
                                        fontSize: 12,
                                        backgroundColor: "#c50f1f",
                                        borderColor: "#c50f1f",
                                        color: "#fff",
                                        ...plainText,
                                    }}
                                >
                                    Restore now
                                </Button>
                                <Button appearance="secondary" onClick={() => setConfirming(false)} style={{ fontSize: 12, ...plainText }}>
                                    Cancel
                                </Button>
                            </div>
                        </div>
                    )}

                    {/*
                     * One card for the whole outcome: what the device is now, what
                     * happened to this project, and the action that follows from it.
                     * Split in two, the same fact (the project was re-imported) was
                     * stated twice — once here and once at the bottom of the step list.
                     */}
                    {result && !result.success && (
                        <div
                            style={{
                                display: "flex",
                                alignItems: "center",
                                gap: 8,
                                padding: "8px 10px",
                                borderRadius: 8,
                                background: "#fdf3f4",
                                border: "1px solid #f3c6ca",
                            }}
                        >
                            <DismissCircleRegular style={{ fontSize: 16, color: "#d13438", flexShrink: 0 }} />
                            <span style={{ fontSize: 12, fontWeight: 600, color: "#c50f1f", flex: 1 }}>{result.message}</span>
                            <Button size="small" appearance="secondary" onClick={() => setConfirming(true)} disabled={running} style={plainText}>
                                Retry
                            </Button>
                        </div>
                    )}

                    {result?.success && (
                        <div
                            style={{
                                border: "1px solid #cfe6d3",
                                borderRadius: 8,
                                padding: 10,
                                background: "#f2f9f3",
                                display: "flex",
                                flexDirection: "column",
                                gap: 6,
                            }}
                        >
                            <div style={{ display: "flex", alignItems: "baseline", gap: 6 }}>
                                <CheckmarkCircleRegular style={{ fontSize: 16, color: "#2e9b4f", flexShrink: 0 }} />
                                <span style={{ fontSize: 12, fontWeight: 700, color: "#25632d" }}>
                                    Factory UI restored on {result.deviceLabel ?? selected?.name ?? "the device"}
                                </span>
                            </div>
                            <div style={{ fontSize: 11, color: "#25632d", lineHeight: 1.6, paddingLeft: 22 }}>
                                {result.imported ? (
                                    <>
                                        {result.importedScreens ?? 0} screens
                                        {result.importedImages != null ? ` + ${result.importedImages} images` : ""} re-imported into this
                                        project
                                        {result.manifestInvalidated
                                            ? " · deploy baseline invalidated, so the next Deploy sends every screen"
                                            : ""}
                                    </>
                                ) : (
                                    <>The device now runs its factory UI. This project was not re-imported.</>
                                )}
                            </div>
                            {result.imported && projectFilePath && (
                                <>
                                    <div style={{ fontSize: 11, color: "#3d6b46", lineHeight: 1.6, paddingLeft: 22 }}>
                                        Reopen the project to see the factory screens — until you do, the editor still holds the old
                                        project in memory, and saving it would overwrite what was just imported.
                                    </div>
                                    <div style={{ display: "flex", alignItems: "center", gap: 8, paddingLeft: 22 }}>
                                        <Button
                                            size="small"
                                            appearance="secondary"
                                            icon={<ArrowClockwiseRegular style={{ fontSize: 13 }} />}
                                            onClick={() => window.location.reload()}
                                            style={plainText}
                                        >
                                            Reopen project
                                        </Button>
                                        <span style={{ fontSize: 11, color: "#7a8699" }}>reloads the editor with the imported project</span>
                                    </div>
                                </>
                            )}
                        </div>
                    )}

                    <StepRows
                        plan={RESET_STEPS}
                        steps={steps}
                        running={running}
                        finished={finished}
                        elapsed={elapsed}
                    />
                        </>
                    )}
                </DrawerBody>
            </Drawer>
        </FluentProvider>
    );
};
