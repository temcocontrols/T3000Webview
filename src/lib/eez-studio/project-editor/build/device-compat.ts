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
 * Faces the panel firmware compiles into the renderer (TC-053 / TC-165).
 *
 * Measured on a T3-TSTAT11-ESP (SN 1028): `device/info.fonts` reports only
 * 10/16/18/30/36/40 + Arial80 while `montserrat_12/14/20` also render, so the
 * device's list is incomplete and cannot be the truth. The studio owns this
 * list — freeze it with the firmware build; `context.fonts` (the device list)
 * is unioned in so a newer firmware reporting more faces does not warn.
 */
export const DEVICE_FONTS: readonly string[] = [
    "lv_font_montserrat_10",
    "lv_font_montserrat_12",
    "lv_font_montserrat_14",
    "lv_font_montserrat_16",
    "lv_font_montserrat_18",
    "lv_font_montserrat_20",
    "lv_font_montserrat_30",
    "lv_font_montserrat_36",
    "lv_font_montserrat_40",
    "Arial80",
];

/**
 * Characters the shipped `lv_font_montserrat_*` faces can draw (TC-086 / TC-143).
 *
 * Measured on the panel: printable ASCII and `°` draw, while `—`, `Ω`, `€`,
 * CJK and emoji draw as empty boxes. Whitespace controls are not glyphs.
 */
function glyphDrawable(ch: string): boolean {
    const cp = ch.codePointAt(0) ?? 0;
    if (cp === 0x09 || cp === 0x0a || cp === 0x0d) return true;
    if (cp >= 0x20 && cp <= 0x7e) return true;
    return ch === "°";
}

/** Fields that carry text the renderer paints. */
const TEXT_FIELDS = ["obj_text", "placeholder", "text"] as const;

/**
 * Unique characters of `texts` that the shipped panel faces have no glyph for
 * (TC-086 / TC-143). Exported so the editor's Checks panel runs the same rule as
 * the deploy-time compatibility check.
 */
export function findUndrawableChars(texts: unknown[]): string[] {
    const out: string[] = [];
    const seen = new Set<string>();
    for (const s of texts) {
        if (typeof s !== "string" || !s) continue;
        for (const ch of s) {
            if (seen.has(ch) || glyphDrawable(ch)) continue;
            seen.add(ch);
            out.push(ch);
        }
    }
    return out;
}

/** Unique characters of a widget's text that the panel font has no glyph for. */
function undrawableChars(w: Record<string, any>): string[] {
    const texts: unknown[] = [];
    for (const f of TEXT_FIELDS) texts.push(w[f]);
    if (Array.isArray(w.options)) for (const o of w.options) texts.push(o);
    return findUndrawableChars(texts);
}

/**
 * True when `projectVersion` is numerically newer than `deviceVersion`
 * ("9.5.0" > "9.1.0") — the studio targets an LVGL newer than the panel
 * renders (TC-062: the protocol gates `schema` only).
 */
export function lvglVersionNewer(projectVersion: string, deviceVersion: string): boolean {
    const p = String(projectVersion || "").split(".").map((n) => parseInt(n, 10) || 0);
    const d = String(deviceVersion || "").split(".").map((n) => parseInt(n, 10) || 0);
    if (p.every((n) => n === 0) || d.every((n) => n === 0)) return false;
    for (let i = 0; i < Math.max(p.length, d.length); i++) {
        const a = p[i] ?? 0;
        const b = d[i] ?? 0;
        if (a !== b) return a > b;
    }
    return false;
}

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

const BASE64_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/** First `count` decoded bytes of a base64 payload, without pulling in atob. */
function firstBytes(b64: string, count: number): number[] {
    const out: number[] = [];
    let buffer = 0;
    let bits = 0;
    for (const ch of b64) {
        const v = BASE64_ALPHABET.indexOf(ch);
        if (v < 0) break;
        buffer = (buffer << 6) | v;
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            out.push((buffer >> bits) & 0xff);
            if (out.length >= count) break;
        }
    }
    return out;
}

/**
 * Signatures the device can decode. `extractDeviceImages` accepts png/jpeg/gif/bmp,
 * so the gate is "is this any image at all", not "is this a PNG".
 */
const IMAGE_SIGNATURES: { label: string; test: (b: number[]) => boolean }[] = [
    { label: "PNG", test: b => b[0] === 0x89 && b[1] === 0x50 && b[2] === 0x4e && b[3] === 0x47 },
    { label: "JPEG", test: b => b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff },
    { label: "GIF", test: b => b[0] === 0x47 && b[1] === 0x49 && b[2] === 0x46 && b[3] === 0x38 },
    { label: "BMP", test: b => b[0] === 0x42 && b[1] === 0x4d },
];

/** True when the payload starts with a signature the device can draw. */
function looksLikeImage(b64: string): boolean {
    const head = firstBytes(b64, 4);
    return head.length >= 4 && IMAGE_SIGNATURES.some(s => s.test(head));
}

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
    /** Font names the device reports (`device/info.fonts`) — unioned with DEVICE_FONTS. */
    fonts?: string[];
}

const SIZE_FIELDS = ["src", "img_released", "img_pressed", "img_disabled"];

function walkWidgets(
    widgets: Record<string, any>,
    screen: string,
    out: CompatFinding[],
    screenNames?: Set<string>,
    deviceFonts?: Set<string>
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

        // Literal-only rendering: the device cannot evaluate an expression, it
        // draws the raw source text on the panel instead (and never the placeholder).
        if (w.text_type === "expression") {
            const source = typeof w.obj_text === "string" && w.obj_text ? ` ("${w.obj_text}")` : "";
            out.push({
                level: "error", screen, widget: key, code: "expression",
                message: `"${key}" uses a text expression${source} — the device cannot evaluate it and draws that source text instead of the value; use a literal text.`,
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

        // Font name (TC-053 / TC-165): the renderer accepts any name and the device
        // cannot say which faces it compiled, so the studio's own list decides.
        if (deviceFonts && typeof w.text_font === "string" && w.text_font && !deviceFonts.has(w.text_font)) {
            out.push({
                level: "warning", screen, widget: key, code: "font-unknown",
                message:
                    `"${key}" uses font "${w.text_font}", which the panel firmware does not ship — ` +
                    `the renderer falls back to its default face. Available: ${[...deviceFonts].join(", ")}.`,
            });
        }

        // Glyph coverage (TC-086 / TC-143): the device stores the text verbatim and
        // the face draws anything outside its range as an empty box.
        const undrawable = undrawableChars(w);
        if (undrawable.length > 0) {
            const face =
                typeof w.text_font === "string" && w.text_font ? w.text_font : "the panel font";
            out.push({
                level: "warning", screen, widget: key, code: "glyph-missing",
                message:
                    `"${key}" contains ${undrawable.map((c) => `"${c}"`).join(", ")}, which ${face} has ` +
                    `no glyph for — the panel draws empty boxes. Use ASCII or "°".`,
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
                    } else if (
                        kind === "screen_change" &&
                        screenNames &&
                        !screenNames.has(String(a.screen))
                    ) {
                        // A renamed or deleted page leaves the old name in the
                        // action; the device builds it and the button silently
                        // does nothing (TC-109).
                        out.push({
                            level: "error", screen, widget: key, code: "action-target",
                            message: `"${key}" ${trigger} changes to screen "${a.screen}", which is not in the project — the button would do nothing.`,
                        });
                    }
                }
            }
        }

        if (w.children) walkWidgets(w.children, screen, out, screenNames, deviceFonts);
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

    const screenNames = new Set(Object.keys(screens || {}));

    // Fonts the panel can draw: the studio's registry + whatever the device
    // reported (a newer firmware that lists more faces must not be flagged).
    const deviceFonts = new Set<string>([
        ...DEVICE_FONTS,
        ...(context?.fonts ?? []).filter((f): f is string => typeof f === "string" && !!f),
    ]);

    for (const [screen, body] of Object.entries(screens || {})) {
        if (!body || typeof body !== "object") continue;

        const declared = new Set(
            (Array.isArray(body.bitmaps) ? body.bitmaps : []).map(String)
        );
        const widgets = body.widgets || {};

        walkWidgets(widgets, screen, findings, screenNames, deviceFonts);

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

        // Fonts used to be skipped here (N3): the renderer accepts any name and
        // `device/info.fonts` is incomplete. The name check now runs against the
        // studio's own DEVICE_FONTS registry (walkWidgets, `font-unknown`) and text
        // is checked for glyphs the faces cannot draw (`glyph-missing`).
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
        if (badPadding || !BASE64_BODY.test(data.slice(0, BASE64_SAMPLE))) {
            findings.push({
                level: "error", screen: "(project)", code: "image-corrupt",
                message:
                    `Image "${name}" is not valid base64 ` +
                    `(${badPadding ? "its length is not a multiple of 4" : "it contains characters base64 cannot hold"})` +
                    ` — the device would store it and draw nothing. Re-add the PNG to that bitmap.`,
            });
            continue;
        }
        /* Valid base64 is not the same as an image: a text file renamed to .png
           encodes perfectly and is stored, and the panel then paints nothing
           (TC-043). The editor cannot decode it either — its Image element stays
           null — but it keeps the data URL in the project, so the gate belongs
           here, before anything is staged. */
        if (!looksLikeImage(data)) {
            findings.push({
                level: "error", screen: "(project)", code: "image-not-image",
                message:
                    `Image "${name}" is base64 but carries no PNG, JPEG, GIF or BMP signature — ` +
                    `the file is not an image (a text file renamed to .png does this). The device ` +
                    `would store it and draw nothing; re-add the real PNG to that bitmap.`,
            });
        }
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
