/**
 * Unit values for every numeric STYLE property.
 *
 * The property grid shows `content` / `none` / `165 px` / `100 %` instead of the
 * raw LVGL integers (`1073741823`, `536870911`, `255`). What matters for the
 * device is that this is a *display* layer only: whatever the user types, the
 * project and the deployed JSON must receive a plain number — never the text
 * with its unit.
 *
 * The audit lists below are a deliberate copy of the sets in
 * lvgl-style-values.ts: if a property is added to one side and not the other,
 * `covers every style property that has a unit` fails.
 */
import { describe, expect, it } from "vitest";

import {
    formatStyleValue,
    hasNamedStyleValue,
    NAMED_STYLE_PROPERTIES,
    parseStyleValue
} from "../../../src/lib/eez-studio/project-editor/lvgl/lvgl-style-values";

/** The v9 encodings, as lvgl-versions.ts builds them. */
const v9 = {
    LV_COORD_MAX: 536870911,
    LV_SIZE_CONTENT: 1073741823,
    LV_PCT: (percent: number) => percent | (1 << 29)
};

/** The v8.4 encodings (13-bit type field). */
const v8 = {
    LV_COORD_MAX: 8191,
    LV_SIZE_CONTENT: 10193,
    LV_PCT: (percent: number) => percent | (1 << 13)
};

// ── the audited property lists ───────────────────────────────────────────────

/** Sizes that can also be `content` / `none`. */
const COORD = ["width", "height", "min_width", "max_width", "min_height", "max_height"];

/** Sizes in pixels (or a percentage). */
const PX = [
    "length", "x", "y",
    "transform_width", "transform_height",
    "translate_x", "translate_y",
    "transform_pivot_x", "transform_pivot_y",
    "pad_top", "pad_bottom", "pad_left", "pad_right",
    "pad_radial", "pad_row", "pad_column",
    "margin_top", "margin_bottom", "margin_left", "margin_right",
    "border_width", "outline_width", "outline_pad",
    "shadow_width", "shadow_ofs_x", "shadow_ofs_y", "shadow_spread",
    "line_width", "line_dash_width", "line_dash_gap",
    "arc_width", "text_letter_space", "text_line_space", "radial_offset"
];

/** 0..255, where 255 covers. */
const OPACITY = [
    "opa", "bg_opa", "bg_main_opa", "bg_grad_opa", "bg_img_opa",
    "bg_img_recolor_opa", "border_opa", "outline_opa", "shadow_opa",
    "img_opa", "img_recolor_opa", "line_opa", "arc_opa", "text_opa",
    "color_filter_opa"
];

const SCALE = ["transform_zoom", "transform_scale_x", "transform_scale_y"];
const ANGLE = ["transform_angle", "transform_rotation", "transform_skew_x", "transform_skew_y"];
const TIME = ["anim_time", "anim_duration"];
const SPEED = ["anim_speed"];
const STOP = ["bg_main_stop", "bg_grad_stop"];
const RADIUS = ["radius"];

/** Style properties that legitimately have no unit. */
const NO_UNIT = [
    "flex_grow",
    "grid_cell_column_pos",
    "grid_cell_column_span",
    "grid_cell_row_pos",
    "grid_cell_row_span",
    "bg_grad",
    "color_filter_dsc"
];

describe("style value units", () => {
    describe("decode", () => {
        it("turns the content / max sentinels into words, in both encodings", () => {
            for (const name of COORD) {
                expect(formatStyleValue(name, 1073741823), name).toBe("content");
                expect(formatStyleValue(name, 10193), name).toBe("content");
                expect(formatStyleValue(name, 536870911), name).toBe("none");
                expect(formatStyleValue(name, 8191), name).toBe("none");
            }
        });

        it("shows plain sizes in pixels, so no value is unit-less", () => {
            for (const name of [...COORD, ...PX]) {
                expect(formatStyleValue(name, 480), name).toBe("480 px");
                expect(formatStyleValue(name, 0), name).toBe("0 px");
                expect(formatStyleValue(name, -25), name).toBe("-25 px");
            }
        });

        it("decodes a stored percentage", () => {
            expect(formatStyleValue("width", v9.LV_PCT(50))).toBe("50 %");
            expect(formatStyleValue("pad_top", v9.LV_PCT(50))).toBe("50 %");
            // ... and the v8.4 encoding of the same value
            expect(formatStyleValue("width", v8.LV_PCT(50))).toBe("50 %");
        });

        it("gives the radius its circle state", () => {
            expect(formatStyleValue("radius", 536870911)).toBe("circle");
            expect(formatStyleValue("radius", 24)).toBe("24 px");
        });

        it("shows an 8-bit opacity as a percentage", () => {
            expect(formatStyleValue("bg_opa", 255)).toBe("100 %");
            expect(formatStyleValue("bg_opa", 0)).toBe("0 %");
            expect(formatStyleValue("bg_opa", 128)).toBe("50.2 %");
            for (const name of OPACITY) {
                expect(formatStyleValue(name, 255), name).toBe("100 %");
            }
        });

        it("shows zoom as a percentage of the normal size", () => {
            for (const name of SCALE) {
                expect(formatStyleValue(name, 256), name).toBe("100 %");
                expect(formatStyleValue(name, 128), name).toBe("50 %");
            }
        });

        it("shows rotation and skew in degrees", () => {
            for (const name of ANGLE) {
                expect(formatStyleValue(name, 450), name).toBe("45°");
                expect(formatStyleValue(name, 45), name).toBe("4.5°");
                expect(formatStyleValue(name, 0), name).toBe("0°");
            }
        });

        it("shows durations and speeds with their unit", () => {
            for (const name of TIME) {
                expect(formatStyleValue(name, 300), name).toBe("300 ms");
            }
            expect(formatStyleValue(SPEED[0], 12)).toBe("12 px/s");
        });

        it("shows a gradient stop as a position", () => {
            for (const name of STOP) {
                expect(formatStyleValue(name, 0), name).toBe("0 %");
                expect(formatStyleValue(name, 128), name).toBe("50.2 %");
                expect(formatStyleValue(name, 255), name).toBe("100 %");
            }
        });

        it("leaves a property it does not know alone", () => {
            for (const name of NO_UNIT) {
                expect(formatStyleValue(name, 1), name).toBeUndefined();
                expect(hasNamedStyleValue(name), name).toBe(false);
            }
            expect(formatStyleValue("not_a_style_prop", 42)).toBeUndefined();
        });
    });

    describe("encode", () => {
        it("writes the sentinel in the project's own encoding", () => {
            expect(parseStyleValue("width", "content", v9)).toBe(1073741823);
            expect(parseStyleValue("width", "content", v8)).toBe(10193);
            expect(parseStyleValue("max_width", "none", v9)).toBe(536870911);
            expect(parseStyleValue("max_width", "none", v8)).toBe(8191);
            expect(parseStyleValue("radius", "circle", v9)).toBe(536870911);
        });

        it("falls back to the current encoding when the version is unknown", () => {
            expect(parseStyleValue("width", "content")).toBe(1073741823);
            expect(parseStyleValue("max_height", "none")).toBe(536870911);
        });

        it("writes a percentage as LV_PCT", () => {
            expect(parseStyleValue("width", "50%", v9)).toBe(v9.LV_PCT(50));
            expect(parseStyleValue("width", "50 %", v9)).toBe(v9.LV_PCT(50));
            expect(parseStyleValue("width", "50%", v8)).toBe(v8.LV_PCT(50));
            expect(parseStyleValue("pad_top", " 50 % ", v9)).toBe(v9.LV_PCT(50));
        });

        it("keeps a bare number meaning what it meant before", () => {
            // px for a size, raw 0..255 for an opacity, 0..256 for a zoom,
            // 0.1 degree for a rotation, milliseconds for a duration.
            expect(parseStyleValue("width", "165", v9)).toBe(165);
            expect(parseStyleValue("bg_opa", "128", v9)).toBe(128);
            expect(parseStyleValue("transform_scale_x", "256", v9)).toBe(256);
            expect(parseStyleValue("transform_angle", "450", v9)).toBe(450);
            expect(parseStyleValue("anim_duration", "300", v9)).toBe(300);
            expect(parseStyleValue("bg_grad_stop", "128", v9)).toBe(128);
        });

        it("converts the percentage spellings of the non-coordinate families", () => {
            expect(parseStyleValue("bg_opa", "100%", v9)).toBe(255);
            expect(parseStyleValue("bg_opa", "50%", v9)).toBe(128);
            expect(parseStyleValue("transform_scale_x", "100%", v9)).toBe(256);
            expect(parseStyleValue("transform_scale_x", "50%", v9)).toBe(128);
            expect(parseStyleValue("bg_main_stop", "50%", v9)).toBe(128);
        });

        it("accepts the unit it printed", () => {
            expect(parseStyleValue("width", "165 px", v9)).toBe(165);
            expect(parseStyleValue("transform_angle", "45 deg", v9)).toBe(450);
            expect(parseStyleValue("transform_angle", "45°", v9)).toBe(450);
            expect(parseStyleValue("anim_time", "300 ms", v9)).toBe(300);
            expect(parseStyleValue("anim_speed", "12 px/s", v9)).toBe(12);
        });

        it("rejects text that is neither a number nor a known state", () => {
            expect(parseStyleValue("width", "", v9)).toBeUndefined();
            expect(parseStyleValue("width", "wide", v9)).toBeUndefined();
            expect(parseStyleValue("bg_opa", "content", v9)).toBeUndefined();
            expect(parseStyleValue("flex_grow", "50%", v9)).toBeUndefined();
        });

        it("tolerates a number that already came from the model", () => {
            // The live preview hands over the committed value, not a string.
            expect(parseStyleValue("width", 165 as any, v9)).toBe(165);
        });
    });

    describe("the device never sees a unit", () => {
        it("returns a plain number (or nothing) for every audited property", () => {
            const inputs = [
                "165 px", "0", "-25", "content", "none", "circle",
                "50 %", "100%", "45 deg", "45°", "300 ms", "12 px/s"
            ];

            for (const name of NAMED_STYLE_PROPERTIES) {
                for (const text of inputs) {
                    const parsed = parseStyleValue(name, text, v9);
                    if (parsed === undefined) {
                        continue;
                    }
                    expect(typeof parsed, `${name} <- "${text}"`).toBe("number");
                    expect(Number.isFinite(parsed), `${name} <- "${text}"`).toBe(true);
                }
            }
        });

        it("round-trips every audited property through format → parse", () => {
            const valueOf = (name: string) =>
                COORD.includes(name)
                    ? 400
                    : OPACITY.includes(name)
                    ? 191
                    : SCALE.includes(name)
                    ? 192
                    : ANGLE.includes(name)
                    ? 450
                    : TIME.includes(name)
                    ? 300
                    : SPEED.includes(name)
                    ? 12
                    : STOP.includes(name)
                    ? 128
                    : 24;

            for (const name of NAMED_STYLE_PROPERTIES) {
                const value = valueOf(name);
                const text = formatStyleValue(name, value);
                expect(typeof text, name).toBe("string");
                expect(parseStyleValue(name, text!, v9), `${name} (${text})`).toBe(value);
            }
        });
    });

    describe("coverage", () => {
        it("covers every style property that has a unit, and only those", () => {
            const expected = [
                ...COORD,
                ...PX,
                ...OPACITY,
                ...SCALE,
                ...ANGLE,
                ...TIME,
                ...SPEED,
                ...STOP,
                ...RADIUS
            ].sort();

            expect(NAMED_STYLE_PROPERTIES).toEqual(expected);
            expect(NAMED_STYLE_PROPERTIES).toHaveLength(68);
        });
    });
});
