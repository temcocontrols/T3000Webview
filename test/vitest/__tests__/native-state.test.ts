/**
 * An untouched "load from device → deploy to device" must reproduce the panel
 * byte-for-byte. The exporter rewrites what it models (injected LVGL defaults,
 * resolved alignment, restored identifiers) and dropped what it does not — which
 * is how an 80 px `Arial80` became a nonexistent `lv_font_montserrat_48` and
 * the value rendered tiny. native-state.ts removes the guessing: the import
 * keeps the served JSON, the deploy puts it back whenever the export is
 * unchanged.
 */
import { describe, expect, it } from "vitest";

import {
    NATIVE_STATE_VERSION,
    buildNativeState,
    restoreUntouchedScreens,
    screenSignature
} from "../../../src/lib/t3-eez-studio/project-editor/build/native-state";

const nativeHome = {
    bg_color: "#000000",
    fonts: [["Arial80", 80]],
    bitmaps: ["logo"],
    widgets: {
        HomeScreen: {
            type: "Widget",
            sub_type: "screen",
            children: {
                TemperatureVal: {
                    type: "Widget",
                    sub_type: "label",
                    x_pos: 11,
                    y_pos: -10,
                    width: 241,
                    height: 0,
                    obj_text: "",
                    text_type: "literal",
                    scrollable: false,
                    style: { MAIN: { DEFAULT: { text_font: "Arial80" } } }
                }
            }
        }
    }
};

/** What the exporter makes of the same screen (normalized/lossy). */
const exportedHome = {
    bg_color: "#000000",
    fonts: [["lv_font_montserrat_48", 48]],
    bitmaps: ["logo"],
    widgets: {
        HomeScreen: {
            type: "Widget",
            sub_type: "screen",
            children: {
                TemperatureVal: {
                    type: "Widget",
                    sub_type: "label",
                    x_pos: 11,
                    y_pos: -10,
                    width: 241,
                    height: 0,
                    obj_text: "",
                    text_type: "literal",
                    style: { MAIN: { DEFAULT: { text_font: "lv_font_montserrat_48" } } }
                }
            }
        }
    }
};

const screens = [{ name: "home_screen", json: nativeHome }];

describe("native state", () => {
    it("restores a screen the user did not touch, exactly as served", () => {
        const state = buildNativeState(screens, { home_screen: exportedHome });
        const { screens: out, restored } = restoreUntouchedScreens(
            { home_screen: exportedHome },
            state
        );
        expect(restored).toEqual(["home_screen"]);
        expect(out.home_screen).toEqual(nativeHome);
    });

    it("keeps the editor's version once the export changed", () => {
        const state = buildNativeState(screens, { home_screen: exportedHome });
        const edited = JSON.parse(JSON.stringify(exportedHome));
        edited.widgets.HomeScreen.children.TemperatureVal.x_pos = 42;
        const { screens: out, restored } = restoreUntouchedScreens(
            { home_screen: edited },
            state
        );
        expect(restored).toEqual([]);
        expect(out.home_screen).toEqual(edited);
    });

    it("ignores the order of the font/bitmap tables", () => {
        // LVGL resolves these by name; traversal order must not look like an edit.
        const reordered = {
            ...exportedHome,
            fonts: [["lv_font_montserrat_48", 48]]
        };
        expect(screenSignature(reordered)).toBe(screenSignature(exportedHome));

        const twoFonts = { ...exportedHome, fonts: [["a", 1], ["b", 2]] };
        const swapped = { ...exportedHome, fonts: [["b", 2], ["a", 1]] };
        expect(screenSignature(twoFonts)).toBe(screenSignature(swapped));
    });

    it("leaves screens the snapshot does not know (added since import)", () => {
        const state = buildNativeState(screens, { home_screen: exportedHome });
        const { screens: out, restored } = restoreUntouchedScreens(
            { home_screen: exportedHome, new_screen: { ...exportedHome } },
            state
        );
        expect(restored).toEqual(["home_screen"]);
        expect(out.new_screen).toBeDefined();
    });

    it("does nothing without a snapshot (project imported before this existed)", () => {
        const { restored } = restoreUntouchedScreens({ home_screen: exportedHome }, null);
        expect(restored).toEqual([]);
    });

    it("does nothing for a snapshot from another version", () => {
        const state = { ...buildNativeState(screens, { home_screen: exportedHome }), version: 99 };
        expect(restoreUntouchedScreens({ home_screen: exportedHome }, state).restored).toEqual([]);
        expect(NATIVE_STATE_VERSION).toBe(1);
    });
});
