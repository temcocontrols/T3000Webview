/**
 * Import → deploy fidelity for fonts.
 *
 * Reported from the field: "load from device", change nothing, deploy back —
 * the home screen's 22.0 temperature renders tiny. The panel declares a custom
 * 80 px font `Arial80` (firmware `ui_font_Arial80.c`, built from arial.ttf,
 * digits + '.' only) for exactly that readout. The loader used to rewrite any
 * non-builtin font to the nearest `MONTSERRAT_<n>`, clamping 80 to 48 — a font
 * the firmware does not even compile in (`CONFIG_LV_FONT_MONTSERRAT_48` is not
 * set), so LVGL fell back to the default small font.
 *
 * The device's own font names must survive the round trip untouched; the
 * exporter already reverses `ARIAL80` → `Arial80` (`toNativeFontId`).
 */
import { describe, expect, it } from "vitest";

import { firmwareToProject, type FirmwareScreen } from "../../../src/lib/t3-eez-studio/project-editor/build/firmware-loader";
import { transformToDeviceJson } from "../../../src/lib/t3-eez-studio/project-editor/build/firmware-export";

/** The home screen as the panel serves it: an 80 px custom font on the value. */
const homeScreen: FirmwareScreen = {
    name: "home_screen",
    json: {
        fonts: [
            ["Arial80", 80],
            ["lv_font_montserrat_18", 18]
        ],
        bitmaps: [],
        widgets: {
            HomeScreen: {
                type: "Widget",
                sub_type: "screen",
                x_pos: 0,
                y_pos: 0,
                width: 480,
                height: 320,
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
                        align: "center",
                        style: {
                            MAIN: {
                                DEFAULT: {
                                    text_color: "#FFFFFF",
                                    text_opa: 255,
                                    text_font: "Arial80",
                                    bg_opa: 0
                                }
                            }
                        }
                    }
                }
            }
        }
    } as any
};

const device = {
    panel_name: "T3-TSTAT11-ESP",
    serial_number: 1028,
    ip_address: "192.168.1.66",
    panel_id: 1028
};

const meta = {
    displaySize: { width: 480, height: 320 },
    lvglVersion: "9.5.0",
    darkTheme: true,
    colorFormat: "RGB"
};

const exportProject = (screens: FirmwareScreen[]) =>
    transformToDeviceJson(
        firmwareToProject(screens, device, meta) as any
    ) as any;

describe("font round trip (load from device → deploy back)", () => {
    it("keeps the panel's custom font on the widget", () => {
        const out = exportProject([homeScreen]);
        expect(
            out.home_screen.widgets.HomeScreen.children.TemperatureVal.style.MAIN
                .DEFAULT.text_font
        ).toBe("Arial80");
    });

    it("does not substitute a MONTSERRAT size the firmware never compiled in", () => {
        const out = exportProject([homeScreen]);
        const fonts = JSON.stringify(out.home_screen.fonts);
        expect(fonts).not.toContain("montserrat_48");
        expect(fonts).not.toContain("MONTSERRAT_48");
    });

    it("advertises the custom font with its real size", () => {
        const out = exportProject([homeScreen]);
        const entry = (out.home_screen.fonts as [string, number][]).find(
            ([name]) => name === "Arial80"
        );
        expect(entry).toEqual(["Arial80", 80]);
    });

    it("still round-trips a built-in font unchanged", () => {
        const builtin: FirmwareScreen = {
            name: "time",
            json: {
                fonts: [["lv_font_montserrat_18", 18]],
                bitmaps: [],
                widgets: {
                    TimeScreen: {
                        type: "Widget",
                        sub_type: "screen",
                        x_pos: 0,
                        y_pos: 0,
                        width: 480,
                        height: 320,
                        children: {
                            Clock: {
                                type: "Widget",
                                sub_type: "label",
                                x_pos: 0,
                                y_pos: 0,
                                width: 100,
                                height: 0,
                                obj_text: "10:20",
                                text_type: "literal",
                                style: {
                                    MAIN: {
                                        DEFAULT: { text_font: "lv_font_montserrat_18" }
                                    }
                                }
                            }
                        }
                    }
                }
            } as any
        };
        const out = exportProject([builtin]);
        expect(
            out.time.widgets.Time.children.Clock.style.MAIN.DEFAULT.text_font
        ).toBe("lv_font_montserrat_18");
    });
});
