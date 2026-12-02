/**
 * The editor preview cannot rasterize a panel's own compiled fonts (e.g. the
 * TSTAT11's `Arial80` = ui_font_Arial80 in the firmware), so LVGL fell back to
 * the default font and the big temperature readout rendered tiny — while the
 * DEPLOY was already correct. The preview now picks the nearest built-in size;
 * this pins that choice.
 */
import { describe, expect, it } from "vitest";

import {
    builtinFontSize,
    closestBuiltinFontNames,
    fontSizeFromName
} from "../../../src/lib/t3-eez-studio/project-editor/lvgl/font-fallback";

const BUILT_INS = [
    "MONTSERRAT_8",
    "MONTSERRAT_10",
    "MONTSERRAT_12",
    "MONTSERRAT_14",
    "MONTSERRAT_16",
    "MONTSERRAT_18",
    "MONTSERRAT_20",
    "MONTSERRAT_30",
    "MONTSERRAT_36",
    "MONTSERRAT_48"
];

describe("preview font fallback", () => {
    it("reads the size out of a builtin name", () => {
        expect(builtinFontSize("MONTSERRAT_48")).toBe(48);
        expect(builtinFontSize("Arial80")).toBe(0);
        expect(builtinFontSize("")).toBe(0);
    });

    it("reads the size out of any font name", () => {
        expect(fontSizeFromName("Arial80")).toBe(80);
        expect(fontSizeFromName("ROBOTO_16")).toBe(16);
        expect(fontSizeFromName("noDigits")).toBe(0);
    });

    it("maps the panel's 80 px font to the largest builtin", () => {
        expect(closestBuiltinFontNames(80, BUILT_INS)[0]).toBe("MONTSERRAT_48");
    });

    it("orders candidates by distance", () => {
        expect(closestBuiltinFontNames(17, BUILT_INS).slice(0, 3)).toEqual([
            "MONTSERRAT_18",
            "MONTSERRAT_16",
            "MONTSERRAT_20"
        ]);
    });

    it("keeps every builtin as a candidate (so a missing size can fall through)", () => {
        expect(closestBuiltinFontNames(11, BUILT_INS)).toHaveLength(BUILT_INS.length);
    });

    it("ignores names that are not builtin fonts", () => {
        expect(closestBuiltinFontNames(16, ["Arial80", "ROBOTO_16"])).toEqual([]);
    });
});
