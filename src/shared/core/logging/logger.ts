/**
 * logger.ts — the front end's single logging entry point.
 *
 * Two layers, one module:
 *
 *   1. transport — `logFrontendEvent()` posts one structured event to the T3000
 *      API (`POST <host>:9103/api/log`), which routes it by category into the
 *      `T3_Webview_*.log` files (`api/src/logging/sinks.rs`) and the DB.
 *      Not a `console` wrapper on purpose: production builds strip `console`
 *      (terser `drop_console` in quasar.config.js) and the webview runs inside
 *      T3000 where a customer has no DevTools, so the files are the only
 *      forensic channel. The API decides whether a level/category is kept
 *      (`api/src/logging/policy.rs`: enabled + min_level per category).
 *
 *   2. trace — `createFeatureTraceLogger()` adds traceId / feature / flow / step
 *      / status on top of the same transport, so a multi-request operation can
 *      be reconstructed from separate log lines. Off unless the runtime config
 *      (`localStorage["t3.config"].log.trace` or `HvConstant.LogConfig.Trace`)
 *      turns it on; `ttlSec`/`expiresAt` make it self-expiring.
 *
 * Callers that only need levels should keep using `LogUtil`
 * (`t3-hvac/Util/LogUtil.ts`), which gates the console mirror and forwards here.
 */
import HvConstant from "@hvac/Data/Constant/HvConstant";

export type FrontendLogLevel = "debug" | "info" | "warn" | "error";

export interface FrontendLogEvent {
    level: FrontendLogLevel;
    category: string;
    message: string;
    params?: unknown[];
    source?: string;
    traceId?: string;
    feature?: string;
    flow?: string;
    step?: string;
    status?: string;
}

/** Longest string kept from a single param — log lines are for reading. */
const MAX_PARAM_STRING = 2000;

const getApiBaseUrl = (): string => {
    if (typeof window !== "undefined") {
        return `${window.location.protocol}//${window.location.hostname}:9103`;
    }
    return "http://localhost:9103";
};

const LOG_ENDPOINT = `${getApiBaseUrl()}/api/log`;

/**
 * Make a param safe to send: an `Error` is otherwise serialised by
 * `JSON.stringify` into `{}` (its fields are not enumerable), which is why
 * `LogUtil.Error("…", err)` used to write a line with no error text at all.
 */
function serializeParam(value: unknown): unknown {
    if (value instanceof Error) {
        // `cause` exists from ES2022; the bundle targets ES2020.
        const cause = (value as Error & { cause?: unknown }).cause;
        return {
            name: value.name,
            message: value.message,
            stack: value.stack,
            ...(cause !== undefined ? { cause: serializeParam(cause) } : {}),
        };
    }
    if (typeof value === "string" && value.length > MAX_PARAM_STRING) {
        return `${value.slice(0, MAX_PARAM_STRING)}… (${value.length} chars)`;
    }
    return value;
}

async function send(payload: Record<string, unknown>): Promise<void> {
    try {
        await fetch(LOG_ENDPOINT, {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify(payload),
        });
    } catch (error) {
        if (import.meta.env.DEV) {
            console.warn("Failed to send log to backend:", error);
        }
    }
}

/**
 * One request in flight at a time, in order.
 *
 * A chatty call site (settings refresh logs whole responses) used to fire all
 * its POSTs at once; this keeps the order and keeps the browser's connection
 * pool free. True batching would need an array endpoint on the API.
 */
let sendChain: Promise<void> = Promise.resolve();

export function logFrontendEvent({
    level,
    category,
    message,
    params,
    source,
    traceId,
    feature,
    flow,
    step,
    status,
}: FrontendLogEvent): Promise<void> {
    const payload: Record<string, unknown> = {
        level,
        category,
        message,
        params: params?.map(serializeParam),
        source,
        traceId,
        feature,
        flow,
        step,
        status,
        timestamp: new Date().toISOString(),
    };
    sendChain = sendChain.then(() => send(payload));
    return sendChain;
}

// ── Tracing ────────────────────────────────────────────────────────────────

export type TraceStepMode = "summary" | "full";
export type TraceIdMode = "page-session" | "per-operation";
export type TraceStatus = "start" | "ok" | "warn" | "fail" | "skip";

export interface TraceRuntimeConfig {
    enabled: boolean;
    profile: string;
    featureFilter: string[];
    stepMode: TraceStepMode;
    includePayload: boolean;
    sampleRate: number;
    ttlSec: number;
    traceIdMode: TraceIdMode;
    consoleMirror: boolean;
    enabledAt?: string;
    expiresAt?: string;
}

export interface TraceEventInput {
    flow: string;
    step: string;
    message: string;
    status?: TraceStatus;
    mode?: TraceStepMode;
    traceId?: string;
    context?: Record<string, unknown>;
    metrics?: Record<string, unknown>;
    details?: Record<string, unknown>;
}

export interface CreateFeatureTraceLoggerOptions {
    feature: string;
    source: string;
    category?: string;
}

const DEFAULT_TRACE_CONFIG: TraceRuntimeConfig = {
    enabled: false,
    profile: "baseline",
    featureFilter: [],
    stepMode: "summary",
    includePayload: false,
    sampleRate: 1,
    ttlSec: 1800,
    traceIdMode: "page-session",
    consoleMirror: false,
};

const normalizeStringArray = (value: unknown): string[] => {
    if (!Array.isArray(value)) return [];
    return value
        .map((item) => String(item ?? "").trim().toLowerCase())
        .filter(Boolean);
};

const readTraceRuntimeConfig = (): TraceRuntimeConfig => {
    const defaults = {
        ...DEFAULT_TRACE_CONFIG,
        ...((HvConstant.LogConfig.Trace as Partial<TraceRuntimeConfig>) || {}),
    } as TraceRuntimeConfig;

    try {
        const raw = localStorage.getItem("t3.config");
        const parsed = raw ? JSON.parse(raw) : null;
        const trace = parsed?.log?.trace;

        if (!trace || typeof trace !== "object") {
            return {
                ...defaults,
                featureFilter: normalizeStringArray(defaults.featureFilter),
            } as TraceRuntimeConfig;
        }

        const merged: TraceRuntimeConfig = {
            ...defaults,
            ...trace,
            featureFilter: normalizeStringArray(trace.featureFilter ?? defaults.featureFilter),
            stepMode: (trace.stepMode === "full" ? "full" : "summary") as TraceStepMode,
            traceIdMode: (trace.traceIdMode === "per-operation"
                ? "per-operation"
                : "page-session") as TraceIdMode,
        };

        if (merged.expiresAt) {
            const expiry = Date.parse(merged.expiresAt);
            if (Number.isFinite(expiry) && Date.now() > expiry) {
                merged.enabled = false;
            }
        }

        return merged;
    } catch {
        return {
            ...defaults,
            featureFilter: normalizeStringArray(defaults.featureFilter),
        } as TraceRuntimeConfig;
    }
};

/**
 * The config lives in `localStorage`, and trace points sit in hot paths (chart
 * refresh), so it is read at most once every few seconds instead of per event.
 */
const TRACE_CONFIG_TTL_MS = 5000;
let traceConfigCache: { value: TraceRuntimeConfig; readAt: number } | null = null;

const getTraceRuntimeConfig = (): TraceRuntimeConfig => {
    const now = Date.now();
    if (traceConfigCache && now - traceConfigCache.readAt < TRACE_CONFIG_TTL_MS) {
        return traceConfigCache.value;
    }
    const value = readTraceRuntimeConfig();
    traceConfigCache = { value, readAt: now };
    return value;
};

const createTraceId = (): string => {
    if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
        return crypto.randomUUID();
    }
    return `trace_${Date.now()}_${Math.random().toString(36).slice(2, 10)}`;
};

const shouldEmitTrace = (
    config: TraceRuntimeConfig,
    feature: string,
    level: FrontendLogLevel,
    mode: TraceStepMode
): boolean => {
    if (!config.enabled) return false;

    if (config.featureFilter.length > 0 && !config.featureFilter.includes(feature.toLowerCase())) {
        return false;
    }

    if (mode === "full" && config.stepMode !== "full") {
        return false;
    }

    if (level === "error" || level === "warn") {
        return true;
    }

    const sampleRate = Math.max(1, Math.floor(Number(config.sampleRate) || 1));
    if (sampleRate <= 1) {
        return true;
    }

    return Math.floor(Math.random() * sampleRate) === 0;
};

const toConsoleMethod = (level: FrontendLogLevel): "log" | "warn" | "error" => {
    if (level === "warn") return "warn";
    if (level === "error") return "error";
    return "log";
};

export function createFeatureTraceLogger(options: CreateFeatureTraceLoggerOptions) {
    let pageSessionTraceId: string | null = null;

    const getTraceId = (config: TraceRuntimeConfig, traceId?: string): string => {
        if (traceId) return traceId;
        if (config.traceIdMode === "per-operation") {
            return createTraceId();
        }
        if (!pageSessionTraceId) {
            pageSessionTraceId = createTraceId();
        }
        return pageSessionTraceId;
    };

    const emit = (level: FrontendLogLevel, event: TraceEventInput): string => {
        const config = getTraceRuntimeConfig();
        const traceId = getTraceId(config, event.traceId);
        const mode = event.mode ?? "summary";

        if (!shouldEmitTrace(config, options.feature, level, mode)) {
            return traceId;
        }

        const payload = {
            traceId,
            profile: config.profile,
            feature: options.feature,
            flow: event.flow,
            step: event.step,
            status: event.status ?? (level === "error" ? "fail" : level === "warn" ? "warn" : "ok"),
            message: event.message,
            timestamp: new Date().toISOString(),
            context: event.context,
            metrics: event.metrics,
            details: config.includePayload ? event.details : undefined,
        };

        if (config.consoleMirror) {
            // This *is* the logging layer: mirroring a trace event to the console
            // is the feature, so the no-console gate does not apply here.
            // eslint-disable-next-line no-console
            console[toConsoleMethod(level)]("[trace]", payload);
        }

        void logFrontendEvent({
            level,
            category: options.category ?? "MESSAGE_ACTION",
            source: options.source,
            message: `[trace] ${options.feature}.${event.flow}.${event.step}`,
            params: [payload],
            traceId,
            feature: options.feature,
            flow: event.flow,
            step: event.step,
            status: payload.status,
        });

        return traceId;
    };

    return {
        start(event: Omit<TraceEventInput, "status">) {
            return emit("info", { ...event, status: "start" });
        },
        info(event: TraceEventInput) {
            return emit("info", event);
        },
        warn(event: TraceEventInput) {
            return emit("warn", { ...event, status: event.status ?? "warn" });
        },
        error(event: TraceEventInput) {
            return emit("error", { ...event, status: event.status ?? "fail" });
        },
        getTraceId() {
            const config = getTraceRuntimeConfig();
            return getTraceId(config);
        },
    };
}
