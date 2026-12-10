/**
 * lvgl-style-values.ts — how a numeric STYLE value is spelled for a human.
 *
 * LVGL keeps a coordinate, an opacity and a duration in the same integer it uses
 * for the value itself, so a property grid that prints the raw number shows
 * `1073741823` where the designer means "as wide as the content", and `255`
 * where they mean "fully opaque". The catalog cannot express that with a plain
 * `PropertyType.Number`, so this module owns the decode/encode and the style
 * catalog attaches it to the properties listed here.
 *
 * Only the listed properties are affected; every other numeric style value keeps
 * rendering its number unchanged.
 *
 * Units, for reference:
 *   - coordinate: device pixels, `50 %` of the parent's content area, or
 *     `content` (measured from the children). `none` is "no limit" and only
 *     means something for min/max width and height.
 *   - opacity: an 8-bit value where 0 is transparent and 255 covers.
 *
 * This module imports nothing: it must stay usable from a unit test without
 * pulling in the editor (and the WASM runtime) behind it.
 */

/**
 * Both encodings of a coordinate sentinel, as plain numbers. They mirror
 * `V8_LV_*` / `V9_LV_*` in lvgl-versions.ts:
 *
 *   v8.4 (13-bit type field): LV_COORD_MAX 8191,      LV_SIZE_CONTENT 10193
 *   v9.x (29-bit type field): LV_COORD_MAX 536870911, LV_SIZE_CONTENT 1073741823
 *
 * Both are recognised when decoding, because a value can come from either
 * runtime — the preview and a project loaded from an older device need not
 * agree. Encoding is the caller's job (see CoordEncoder).
 */
export const LV_SIZE_CONTENT_VALUES = [10193, 1073741823];
export const LV_COORD_MAX_VALUES = [8191, 536870911];

/** How to encode a coordinate for the project's LVGL version. */
export interface CoordEncoder {
    LV_COORD_MAX: number;
    LV_SIZE_CONTENT: number;
    LV_PCT: (percent: number) => number;
}

/**
 * `LV_STYLE_*` sizes that can also mean "as big as the content" (`content`) or
 * "no limit" (`none`). Percentages are relative to the parent's content area.
 */
const COORD_PROPS = new Set([
    "width",
    "height",
    "min_width",
    "max_width",
    "min_height",
    "max_height"
]);

/** Sizes in pixels, or a percentage of the parent's content area. */
const PX_PROPS = new Set([
    "length",
    "x",
    "y",
    "transform_width",
    "transform_height",
    "translate_x",
    "translate_y",
    "transform_pivot_x",
    "transform_pivot_y",
    "pad_top",
    "pad_bottom",
    "pad_left",
    "pad_right",
    "pad_radial",
    "pad_row",
    "pad_column",
    "margin_top",
    "margin_bottom",
    "margin_left",
    "margin_right",
    "border_width",
    "outline_width",
    "outline_pad",
    "shadow_width",
    "shadow_ofs_x",
    "shadow_ofs_y",
    "shadow_spread",
    "line_width",
    "line_dash_width",
    "line_dash_gap",
    "arc_width",
    "text_letter_space",
    "text_line_space",
    "radial_offset"
]);

/** Radius: pixels, a percentage, or `LV_RADIUS_CIRCLE`. */
const RADIUS_PROPS = new Set(["radius"]);

/** Zoom where 256 is the normal size (`LV_IMG_ZOOM_NONE`). */
const SCALE_PROPS = new Set([
    "transform_zoom",
    "transform_scale_x",
    "transform_scale_y"
]);

/** Rotation and skew, in 0.1 degree units (450 = 45 deg). */
const ANGLE_PROPS = new Set([
    "transform_angle",
    "transform_rotation",
    "transform_skew_x",
    "transform_skew_y"
]);

/** Durations in milliseconds. */
const TIME_PROPS = new Set(["anim_time", "anim_duration"]);

/** Animation speed in pixels per second. */
const SPEED_PROPS = new Set(["anim_speed"]);

/** Gradient position: 0 is the top/left side, 255 the bottom/right side. */
const STOP_PROPS = new Set(["bg_main_stop", "bg_grad_stop"]);

/** `LV_STYLE_*` opacities: 8-bit, where 255 is "cover". */
const OPACITY_PROPS = new Set([
    "opa",
    "bg_opa",
    "bg_main_opa",
    "bg_grad_opa",
    "bg_img_opa",
    "bg_img_recolor_opa",
    "border_opa",
    "outline_opa",
    "shadow_opa",
    "img_opa",
    "img_recolor_opa",
    "line_opa",
    "arc_opa",
    "text_opa",
    "color_filter_opa"
]);

/** A number with an optional trailing unit: "480 px", "50 %", "450 deg", "0 ms". */
const NUMBER_WITH_UNIT = /^(-?\d+(?:\.\d+)?)\s*(px\/s|px|ms|deg|°|%)?$/;

/** `480 px` → { value: 480, unit: "px" }; `content` → undefined. */
function numberAndUnit(
    text: string
): { value: number; unit: string } | undefined {
    const match = NUMBER_WITH_UNIT.exec(text.trim().toLowerCase());
    return match ? { value: Number(match[1]), unit: match[2] || "" } : undefined;
}

/** `value` of a `0..max` range as a readable percentage (one decimal at most). */
function percentOfRange(value: number, max: number): string {
    const clamped = Math.min(max, Math.max(0, value));
    return Math.round(((clamped / max) * 100) * 10) / 10 + " %";
}

/** True when `value` carries a percentage in `mask` of `bits` low bits. */
function percentInBits(value: number, bits: number): number | undefined {
    if ((value & ~bits) === 0) {
        return undefined;
    }
    const magnitude = value & bits;
    return magnitude <= 100 ? magnitude : undefined;
}

/**
 * A coordinate as text: `content`, `none`, `50 %`, or the plain pixel count.
 *
 * Both the v8 (13-bit) and the v9 (29-bit) encodings of a sentinel are
 * recognised, because the value can come from either runtime — the editor's
 * preview and a project loaded from an older device do not have to agree.
 */
export function formatStyleCoord(value: number): string | undefined {
    if (typeof value !== "number" || isNaN(value)) {
        return undefined;
    }
    if (LV_SIZE_CONTENT_VALUES.indexOf(value) != -1) {
        return "content";
    }
    if (LV_COORD_MAX_VALUES.indexOf(value) != -1) {
        return "none";
    }
    const asV9 = percentInBits(value, 0x1fffffff);
    if (asV9 != undefined) {
        return asV9 + " %";
    }
    const asV8 = percentInBits(value, 0x1fff);
    if (asV8 != undefined) {
        return asV8 + " %";
    }
    return value + " px";
}

/** An opacity (0..255) as a percentage. */
export function formatStyleOpacity(value: number): string | undefined {
    if (!isNumber(value)) {
        return undefined;
    }
    return percentOfRange(value, 255);
}

/**
 * A plain length in pixels, or a percentage of the parent's content area.
 *
 * Deliberately does NOT reuse the `content` / `none` words: those only mean
 * something for width/height and their min/max, and a padding that happened to
 * hold such an integer must not read as "content".
 */
export function formatStylePx(value: number): string | undefined {
    if (!isNumber(value)) {
        return undefined;
    }
    if (LV_COORD_MAX_VALUES.indexOf(value) != -1) {
        // Nothing sensible to show, and it should not occur; keep it obvious.
        return String(value);
    }
    const asV9 = percentInBits(value, 0x1fffffff);
    if (asV9 != undefined) {
        return asV9 + " %";
    }
    const asV8 = percentInBits(value, 0x1fff);
    if (asV8 != undefined) {
        return asV8 + " %";
    }
    return value + " px";
}

/** Radius: `circle`, a percentage, or pixels. */
export function formatStyleRadius(value: number): string | undefined {
    if (!isNumber(value)) {
        return undefined;
    }
    if (LV_COORD_MAX_VALUES.indexOf(value) != -1) {
        return "circle";
    }
    return formatStyleCoord(value);
}

/** Zoom, where 256 is the normal size. */
export function formatStyleScale(value: number): string | undefined {
    if (!isNumber(value)) {
        return undefined;
    }
    return Math.round((value / 256) * 100 * 10) / 10 + " %";
}

/** Rotation/skew, stored in 0.1 degree units. */
export function formatStyleAngle(value: number): string | undefined {
    if (!isNumber(value)) {
        return undefined;
    }
    return Math.round(value) / 10 + "°";
}

/** A duration in milliseconds. */
export function formatStyleTime(value: number): string | undefined {
    return isNumber(value) ? value + " ms" : undefined;
}

/** An animation speed in pixels per second. */
export function formatStyleSpeed(value: number): string | undefined {
    return isNumber(value) ? value + " px/s" : undefined;
}

/** A gradient position: 0 is the top/left side, 255 the bottom/right side. */
export function formatStyleStop(value: number): string | undefined {
    return isNumber(value) ? percentOfRange(value, 255) : undefined;
}

function isNumber(value: unknown): value is number {
    return typeof value === "number" && !isNaN(value);
}

/** The formatter a style property uses, if it has one. */
function formatterFor(
    propertyName: string
): ((value: number) => string | undefined) | undefined {
    if (COORD_PROPS.has(propertyName)) {
        return formatStyleCoord;
    }
    if (RADIUS_PROPS.has(propertyName)) {
        return formatStyleRadius;
    }
    if (PX_PROPS.has(propertyName)) {
        return formatStylePx;
    }
    if (OPACITY_PROPS.has(propertyName)) {
        return formatStyleOpacity;
    }
    if (SCALE_PROPS.has(propertyName)) {
        return formatStyleScale;
    }
    if (ANGLE_PROPS.has(propertyName)) {
        return formatStyleAngle;
    }
    if (TIME_PROPS.has(propertyName)) {
        return formatStyleTime;
    }
    if (SPEED_PROPS.has(propertyName)) {
        return formatStyleSpeed;
    }
    if (STOP_PROPS.has(propertyName)) {
        return formatStyleStop;
    }
    return undefined;
}

/** Does this style property have a named spelling? */
export function hasNamedStyleValue(propertyName: string): boolean {
    return formatterFor(propertyName) != undefined;
}

/**
 * Every style property this module knows how to spell, sorted. The audit test
 * pins this list, so adding a numeric style property without deciding its unit
 * shows up as a failing test instead of a bare number in the panel.
 */
export const NAMED_STYLE_PROPERTIES: string[] = Array.from(
    new Set([
        ...COORD_PROPS,
        ...PX_PROPS,
        ...RADIUS_PROPS,
        ...OPACITY_PROPS,
        ...SCALE_PROPS,
        ...ANGLE_PROPS,
        ...TIME_PROPS,
        ...SPEED_PROPS,
        ...STOP_PROPS
    ])
).sort();

/** Text for a style value, or undefined to leave the plain number alone. */
export function formatStyleValue(
    propertyName: string,
    value: number
): string | undefined {
    const formatter = formatterFor(propertyName);
    return formatter ? formatter(value) : undefined;
}

/**
 * Encode what the user typed, in the encoding the caller supplies for the
 * project's LVGL version. Returns undefined when the text is not a named form,
 * so the caller keeps its normal number parsing (`480` stays 480 px, `128` stays
 * raw opacity).
 */
export function parseStyleValue(
    propertyName: string,
    text: string,
    coord?: CoordEncoder
): number | undefined {
    // The live preview passes the committed value, which may already be a number.
    const lower = String(text ?? "")
        .trim()
        .toLowerCase();
    if (!lower) {
        return undefined;
    }

    // Named states that are not numbers at all.
    if (COORD_PROPS.has(propertyName)) {
        if (lower === "content" || lower === "size_content") {
            return coord
                ? coord.LV_SIZE_CONTENT
                : LV_SIZE_CONTENT_VALUES[LV_SIZE_CONTENT_VALUES.length - 1];
        }
        if (lower === "none" || lower === "max" || lower === "no limit") {
            return coord
                ? coord.LV_COORD_MAX
                : LV_COORD_MAX_VALUES[LV_COORD_MAX_VALUES.length - 1];
        }
    }
    if (RADIUS_PROPS.has(propertyName) && (lower === "circle" || lower === "max")) {
        return coord
            ? coord.LV_COORD_MAX
            : LV_COORD_MAX_VALUES[LV_COORD_MAX_VALUES.length - 1];
    }

    const scalar = numberAndUnit(lower);
    if (!scalar) {
        return undefined;
    }

    if (scalar.unit === "%") {
        const percent = Math.round(scalar.value);
        if (COORD_PROPS.has(propertyName) || PX_PROPS.has(propertyName) || RADIUS_PROPS.has(propertyName)) {
            return coord ? coord.LV_PCT(percent) : undefined;
        }
        if (OPACITY_PROPS.has(propertyName) || STOP_PROPS.has(propertyName)) {
            return Math.round((Math.min(100, Math.max(0, percent)) / 100) * 255);
        }
        if (SCALE_PROPS.has(propertyName)) {
            return Math.round((percent / 100) * 256);
        }
        return undefined;
    }

    if (ANGLE_PROPS.has(propertyName) && (scalar.unit === "deg" || scalar.unit === "°")) {
        return Math.round(scalar.value * 10);
    }

    // "480 px", "0 ms", "12 px/s" and a bare number all carry their value as-is.
    if (
        scalar.unit === "" ||
        scalar.unit === "px" ||
        scalar.unit === "ms" ||
        scalar.unit === "px/s"
    ) {
        return scalar.value;
    }

    return undefined;
}
