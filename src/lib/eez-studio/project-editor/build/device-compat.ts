/**
 * device-compat.ts — what the device renderer can and cannot draw.
 *
 * The device renders the exported JSON literally: it builds the widget tree from
 * `sub_type`, draws literal text only, and executes exactly three actions
 * (`screen_change`, `flag_modify`, `call`). Anything else must be surfaced to
 * the user BEFORE the deploy, not discovered afterwards on a dark panel.
 *
 * Pure functions over the exported device JSON: no I/O, no React, so this is
 * reusable from the Design Hub, the editor toolbar and a CLI, and is trivially
 * unit-testable (see test/vitest/__tests__/device-compat.test.ts).
 */

export type CompatLevel = "error" | "warning";

export interface CompatFinding {
    level: CompatLevel;
    screen: string;
    /** Widget key inside the screen, when the finding is widget-scoped. */
    widget?: string;
    /** Stable code, e.g. "expression", "unsupported-widget", "image-missing". */
    code: string;
    message: string;
}

export interface CompatReport {
    findings: CompatFinding[];
    errors: number;
    warnings: number;
    /** True when the deploy may proceed (warnings only). */
    ok: boolean;
}

/**
 * sub_types the device renderer maps to a real LVGL widget
 * (main/TemcoScreen/ui_json_render.c, create_widget()).
 */
const RENDERABLE = new Set([
    "screen", "panel", "label", "textarea", "button", "imagebutton",
    "image", "switch", "checkbox", "dropdown", "roller",
    "arc", "calendar", "keyboard",
]);

/**
 * sub_types the exporter emits but the renderer has no branch for: they fall
 * through to a bare `lv_obj`, so the panel shows an empty container where the
 * editor shows a control.
 */
const KNOWN_UNSUPPORTED: Record<string, string> = {
    bar: "a bar is drawn as an empty container",
    slider: "a slider is drawn as an empty container",
    user_widget: "a user widget cannot be drawn yet",
};

/** Actions the renderer executes; anything else is dropped silently. */
const ACTIONS = new Set(["screen_change", "flag_modify", "call"]);

/** 512 KB is the device's hard request limit (400 for anything larger). */
const SCREEN_SIZE_WARN_BYTES = 400 * 1024;

/**
 * Per-file limit for one staged JSON body.
 *
 * Measured on a T3-TSTAT11-ESP (SN 1028): a 262,144 B body is accepted and
 * 263,168 B is refused with 413 `file_too_large`; the device reports the same
 * number as `storage/capacity.max_file`. An image is staged as
 * `{name, data_base64}`, and base64 costs 4/3 of the PNG, so a PNG over
 * ~192 KB never fits.
 *
 * `images/push` does NOT enforce this — it stores whatever it is given and the
 * picture then never renders — so the size has to be rejected here, before the
 * deploy starts.
 */
export const DEVICE_MAX_FILE_BYTES = 256 * 1024;

/** Approximate framing of `{"name":"<name>","data_base64":"<data>"}`. */
const IMAGE_BODY_OVERHEAD = 32;

/** What a base64 payload may contain; the device decodes it before rendering. */
const BASE64_BODY = /^[A-Za-z0-9+/]*={0,2}$/;

/** Longest slice of a payload worth regex-testing; the rest only needs the length check. */
const BASE64_SAMPLE = 4096;

/**
 * What the project can hand the device. Optional: without it the checks below
 * cannot know whether an image will actually be staged, so they are skipped.
 */
export interface CompatContext {
    /** `project.bitmaps` — every bitmap the project declares. */
    bitmaps?: { name?: unknown; image?: unknown }[];
    /** Images that will be staged (`extractDeviceImages`).
     *  When omitted, every declared bitmap is assumed to be stageable. */
    stagedImages?: { name?: unknown; data_base64?: string }[];
    /** Per-file cap in bytes; pass `storage/capacity.max_file` when known. */
    maxFile?: number;
    /** Fonts the panel ships (`device/info.fonts`). When given, a screen that asks
     *  for anything else is reported — LVGL falls back to a default face, so the
     *  text still appears, only in the wrong font. */
    availableFonts?: string[];
}

const SIZE_FIELDS = ["src", "img_released", "img_pressed", "img_disabled"];

function walkWidgets(
    widgets: Record<string, any>,
    screen: string,
    out: CompatFinding[]
): void {
    for (const [key, w] of Object.entries(widgets || {})) {
        if (!w || typeof w !== "object") continue;

        const sub = String(w.sub_type ?? "");
        if (KNOWN_UNSUPPORTED[sub]) {
            out.push({
                level: "error", screen, widget: key, code: "unsupported-widget",
                message: `"${key}" is a ${sub.replace("_", " ")} — ${KNOWN_UNSUPPORTED[sub]}.`,
            });
        } else if (sub && !RENDERABLE.has(sub)) {
            out.push({
                level: "error", screen, widget: key, code: "unknown-widget",
                message: `"${key}" has sub_type "${sub}", which is not implemented on the device.`,
            });
        }

        // Literal-only rendering: expressions are drawn as their raw source text.
        if (w.text_type === "expression") {
            out.push({
                level: "warning", screen, widget: key, code: "expression",
                message: `"${key}" uses a text expression — the device will show the raw expression, not the value.`,
            });
        }
        for (const f of ["value_type", "value_left_type", "checked_type"]) {
            if (w[f] === "expression") {
                out.push({
                    level: "warning", screen, widget: key, code: "expression",
                    message: `"${key}" uses a data-bound ${f.replace("_type", "")} — it will not update on the device.`,
                });
            }
        }

        if (sub === "imagebutton" && !w.img_released) {
            out.push({
                level: "warning", screen, widget: key, code: "image-button-empty",
                message: `"${key}" is an image button with no image.`,
            });
        }

        const events = w.events;
        if (events && typeof events === "object") {
            for (const [trigger, body] of Object.entries<any>(events)) {
                const acts = Array.isArray(body?.actions) ? body.actions : [];
                for (const a of acts) {
                    const kind = String(a?.action ?? "");
                    if (!kind) continue;
                    if (!ACTIONS.has(kind)) {
                        out.push({
                            level: "error", screen, widget: key, code: "action",
                            message: `"${key}" ${trigger} runs "${kind}", which the device cannot execute.`,
                        });
                    } else if (kind === "call") {
                        out.push({
                            level: "warning", screen, widget: key, code: "action-call",
                            message: `"${key}" ${trigger} calls "${a?.function ?? "?"}", which only runs if the firmware ships that handler.`,
                        });
                    } else if (kind === "flag_modify" && !a?.target) {
                        out.push({
                            level: "warning", screen, widget: key, code: "action-target",
                            message: `"${key}" ${trigger} has a flag_modify with no target.`,
                        });
                    } else if (kind === "screen_change" && !a?.screen) {
                        // Never intentional — it leaves a button that navigates
                        // nowhere. It is also the fingerprint of a project whose
                        // action parameters were lost on save (the model fell
                        // back to the base action class), which once produced
                        // `screen: ""` for every navigation on a panel.
                        out.push({
                            level: "error", screen, widget: key, code: "action-target",
                            message: `"${key}" ${trigger} has a screen_change with no target screen — the button would do nothing.`,
                        });
                    }
                }
            }
        }

        if (w.children) walkWidgets(w.children, screen, out);
    }
}

function collectImages(widgets: Record<string, any>, into: Set<string>): void {
    for (const w of Object.values(widgets || {})) {
        if (!w || typeof w !== "object") continue;
        for (const f of SIZE_FIELDS) {
            const v = (w as any)[f];
            if (typeof v === "string" && v) into.add(v);
        }
        if ((w as any).children) collectImages((w as any).children, into);
    }
}

/**
 * Check every exported screen against what the device renderer can draw.
 * Defensive: malformed input yields no findings rather than throwing.
 */
export function checkDeviceCompatibility(
    screens: Record<string, any>,
    context?: CompatContext
): CompatReport {
    const findings: CompatFinding[] = [];

    // The set of images the deploy can actually deliver. A name the panel
    // cannot resolve renders as nothing — no placeholder, no error, just an
    // empty area — so a reference the deploy cannot satisfy must not ship.
    const declaredBitmaps = new Set<string>();
    for (const bmp of context?.bitmaps || []) {
        const name = typeof bmp?.name === "string" ? bmp.name.trim() : "";
        if (name) declaredBitmaps.add(name);
    }
    const stagedImages = context?.stagedImages
        ? new Set(
              context.stagedImages
                  .filter((img) => typeof img?.data_base64 === "string" && img.data_base64)
                  .map((img) => String(img?.name ?? "").trim())
                  .filter(Boolean)
          )
        : null;

    /** Fonts the panel actually ships; null = unknown, so nothing is reported. */
    const deviceFonts = Array.isArray(context?.availableFonts)
        ? new Set(context.availableFonts.map((f) => String(f).trim()).filter(Boolean))
        : null;

    for (const [screen, body] of Object.entries(screens || {})) {
        if (!body || typeof body !== "object") continue;

        const declared = new Set(
            (Array.isArray(body.bitmaps) ? body.bitmaps : []).map(String)
        );
        const widgets = body.widgets || {};

        walkWidgets(widgets, screen, findings);

        // Referenced-but-undeclared images (they would render blank on the panel).
        const referenced = new Set<string>();
        collectImages(widgets, referenced);
        for (const image of referenced) {
            if (!declared.has(image)) {
                findings.push({
                    level: "warning", screen, code: "image-undeclared",
                    message: `Screen "${screen}" uses image "${image}", which is not in its bitmaps list.`,
                });
            }
        }

        // The wallpaper is referenced by name only (`bg_image`) and the widget
        // walk cannot see it, yet it is the most visible image on the screen.
        const wallpaper = typeof body.bg_image === "string" ? body.bg_image.trim() : "";
        if (wallpaper) referenced.add(wallpaper);

        if (context?.bitmaps) {
            for (const image of referenced) {
                if (!declaredBitmaps.has(image)) {
                    findings.push({
                        level: "error", screen, code: "image-missing",
                        message:
                            `Screen "${screen}" references image "${image}", but the project has no ` +
                            `bitmap with that name — the deploy would leave it blank. Re-import the ` +
                            `device UI (Load from Device) or add the PNG under Bitmaps.`,
                    });
                } else if (stagedImages && !stagedImages.has(image)) {
                    // The name is declared but carries no data (imported while the
                    // device did not have the file, or added without a PNG), so
                    // nothing is uploaded and the device draws an empty area.
                    findings.push({
                        level: "error", screen, code: "image-missing",
                        message:
                            `Image "${image}" has no image data, so it will not be deployed and ` +
                            `"${screen}" would show a blank area. Re-add the PNG to that bitmap ` +
                            `(Bitmaps → "${image}") or re-import the device UI.`,
                    });
                }
            }
        }

        const bytes = JSON.stringify(body).length;
        if (bytes > SCREEN_SIZE_WARN_BYTES) {
            findings.push({
                level: "warning", screen, code: "screen-too-large",
                message: `Screen "${screen}" is ${Math.round(bytes / 1024)} KB; the device limit is 512 KB per request.`,
            });
        }

        // Fonts: a missing face is not fatal (LVGL falls back to the default), but
        // the label then measures differently and can clip — worth saying before
        // someone stares at the panel wondering why the text looks wrong.
        if (deviceFonts) {
            for (const entry of Array.isArray(body.fonts) ? body.fonts : []) {
                const name = String(Array.isArray(entry) ? entry[0] ?? "" : entry ?? "").trim();
                if (!name || deviceFonts.has(name)) continue;
                findings.push({
                    level: "warning", screen, code: "font-missing",
                    message:
                        `Screen "${screen}" asks for "${name}", which this device does not ship — ` +
                        `the label falls back to the default font and may clip. Pick one of: ` +
                        `${[...deviceFonts].join(", ")}.`,
                });
            }
        }
    }

    // Per-file cap, checked once per image rather than per referencing screen.
    const maxFile = context?.maxFile ?? DEVICE_MAX_FILE_BYTES;
    if (maxFile > 0) {
        for (const img of context?.stagedImages || []) {
            const name = String(img?.name ?? "").trim();
            const data = typeof img?.data_base64 === "string" ? img.data_base64 : "";
            if (!name || !data) continue;
            // Cheap lower bound first: only measure exactly when it is close.
            if (data.length + name.length + IMAGE_BODY_OVERHEAD <= maxFile) continue;
            const bodyBytes = JSON.stringify({ name, data_base64: data }).length;
            if (bodyBytes > maxFile) {
                findings.push({
                    level: "error", screen: "(project)", code: "image-too-large",
                    message:
                        `Image "${name}" uploads as ${Math.round(bodyBytes / 1024)} KB, over the ` +
                        `device's ${Math.round(maxFile / 1024)} KB per-file limit — the deploy would ` +
                        `fail on that file. Re-encode the PNG (palette, 256 colours) so the base64 ` +
                        `body fits.`,
                });
            }
        }
    }

    // Payload shape: the device stores the body and only fails when the renderer
    // tries to decode it (N13), so a bitmap whose data is not base64 — an import
    // that copied a text placeholder, a truncated data URL — would deploy
    // "successfully" and draw nothing. Independent of the size cap.
    for (const img of context?.stagedImages || []) {
        const name = String(img?.name ?? "").trim();
        const data = typeof img?.data_base64 === "string" ? img.data_base64 : "";
        if (!name || !data) continue;
        const badPadding = data.length % 4 !== 0;
        if (!badPadding && BASE64_BODY.test(data.slice(0, BASE64_SAMPLE))) continue;
        findings.push({
            level: "error", screen: "(project)", code: "image-corrupt",
            message:
                `Image "${name}" is not valid base64 ` +
                `(${badPadding ? "its length is not a multiple of 4" : "it contains characters base64 cannot hold"})` +
                ` — the device would store it and draw nothing. Re-add the PNG to that bitmap.`,
        });
    }

    const errors = findings.filter((f) => f.level === "error").length;
    return { findings, errors, warnings: findings.length - errors, ok: errors === 0 };
}

/** One line per finding, for logs and the deploy drawer's error text. */
export function formatCompatFindings(findings: CompatFinding[]): string {
    return findings
        .map((f) => `${f.screen}${f.widget ? `/${f.widget}` : ""}: ${f.message}`)
        .join(" · ");
}
