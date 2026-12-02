/**
 * A screen background colour the user picked must actually be visible.
 *
 * The firmware applies the file-level `bg_color` to the screen and then paints
 * its own opaque, full-screen `ui_img_background` over it (ui_json_render.c
 * `build_screen()`), so that colour can never be seen. A child widget is drawn
 * above the image, so a non-default colour is exported as one: a full-screen
 * panel named `BgPanel`, first in `children`.
 *
 * Guards, all pinned here:
 *  - the theme default colour (#000000 dark / #FFFFFF light) adds nothing, so
 *    factory screens export exactly as before;
 *  - the panel is emitted once, and never twice — including for a screen that
 *    already carries its own full-screen panel after a "Load from device".
 */
import { describe, expect, it } from "vitest";

import {
    BG_PANEL_CHILD_NAME,
    transformToDeviceJson,
} from "../../../src/lib/t3-eez-studio/project-editor/build/firmware-export";
import { firmwareToProject } from "../../../src/lib/t3-eez-studio/project-editor/build/firmware-loader";

const device = {
    panel_name: "T3-TSTAT11-ESP",
    serial_number: 1028,
    ip_address: "192.168.1.66",
    panel_id: 1028,
};

const meta = {
    displaySize: { width: 480, height: 320 },
    lvglVersion: "9.1.0",
    darkTheme: true,
    colorFormat: "RGB",
};

const startUpScreen = (bgColor: string, extraChildren: Record<string, any> = {}) => ({
    bg_color: bgColor,
    fonts: [["lv_font_montserrat_40", 40]],
    bitmaps: [],
    widgets: {
        StartUpScreen: {
            type: "Widget",
            sub_type: "screen",
            width: 0,
            height: 0,
            x_pos: 0,
            y_pos: 0,
            children: {
                Label1: {
                    type: "Widget",
                    sub_type: "label",
                    align: "center",
                    width: 0,
                    height: 0,
                    x_pos: 0,
                    y_pos: 0,
                    obj_text: "Tstat - 11",
                },
                ...extraChildren,
            },
        },
    },
});

const exportScreen = (json: any) =>
    (transformToDeviceJson(
        firmwareToProject([{ name: "start_up_screen", json }] as any, device as any, meta as any) as any
    ) as any).start_up_screen;

describe("custom screen background", () => {
    it("emits a full-screen panel for a non-default colour, first in line", () => {
        const screen = exportScreen(startUpScreen("#3F9350"));
        const names = Object.keys(screen.widgets.StartUpScreen.children);
        expect(names[0]).toBe(BG_PANEL_CHILD_NAME);

        const panel = screen.widgets.StartUpScreen.children[BG_PANEL_CHILD_NAME];
        expect(panel.sub_type).toBe("panel");
        expect(panel.width).toBe(480);
        expect(panel.height).toBe(320);
        expect(panel.x_pos).toBe(0);
        expect(panel.y_pos).toBe(0);
        expect(panel.style.MAIN.DEFAULT).toEqual({
            bg_color: "#3F9350",
            bg_opa: 255,
            radius: 0,
            border_width: 0,
        });
        // The colour still travels in the file-level field, unchanged.
        expect(screen.bg_color).toBe("#3F9350");
    });

    it("adds nothing for the theme default colour", () => {
        const screen = exportScreen(startUpScreen("#000000"));
        expect("children" in screen.widgets.StartUpScreen).toBe(true);
        expect(screen.widgets.StartUpScreen.children[BG_PANEL_CHILD_NAME]).toBeUndefined();
        expect(Object.keys(screen.widgets.StartUpScreen.children)).toEqual(["Label1"]);
    });

    it("does not add a second panel when the screen already has one", () => {
        const withPanel = startUpScreen("#3F9350", {
            BgPanel: {
                type: "Widget",
                sub_type: "panel",
                x_pos: 0,
                y_pos: 0,
                width: 480,
                height: 320,
                style: { MAIN: { DEFAULT: { bg_color: "#3F9350", bg_opa: 255 } } },
            },
        });
        const screen = exportScreen(withPanel);
        const names = Object.keys(screen.widgets.StartUpScreen.children).filter(
            (name) => name === BG_PANEL_CHILD_NAME
        );
        expect(names).toHaveLength(1);
    });
});
