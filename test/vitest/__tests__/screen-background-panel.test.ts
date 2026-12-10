/**
 * Screen wallpaper: the file-level `bg_image` field.
 *
 * The firmware (ui_json_render.c `build_screen()`) paints `bg_image` opaque over
 * `bg_color`, `""` means "colour only", and a *missing* field means "legacy:
 * paint the compiled ui_img_background". So the hub has to carry the name both
 * wall? No: the hub has to carry the name both ways. The child colour panel it
 * used to need is kept for now, but only on screens with no wallpaper (see
 * firmware-export.ts) — once the firmware reads the field it goes away.
 *
 * Pinned here:
 *  - colour only → `bg_image: ""`, `bg_color` preserved, transitional panel kept;
 *  - wallpaper → `bg_image: "background"`, the name in `bitmaps`, and NEVER a
 *    colour panel on top of it;
 *  - omitted field (old device file) → treated as `"background"`, on the import
 *    panel and in the project's bitmap list (so step 4.5 pulls the image);
 *  - a screen that already carries its own full-screen panel keeps exactly one.
 */
import { describe, expect, it } from "vitest";

import {
    BG_PANEL_CHILD_NAME,
    transformToDeviceJson,
} from "../../../src/lib/eez-studio/project-editor/build/firmware-export";
import { firmwareToProject } from "../../../src/lib/eez-studio/project-editor/build/firmware-loader";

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

const startUpScreen = (
    bgColor: string,
    bgImage?: string,
    extraChildren: Record<string, any> = {}
) => ({
    bg_color: bgColor,
    // `undefined` leaves the field out entirely: that is what a device file
    // written by older firmware looks like.
    ...(bgImage === undefined ? {} : { bg_image: bgImage }),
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

const buildProject = (json: any) =>
    firmwareToProject(
        [{ name: "start_up_screen", json }] as any,
        device as any,
        meta as any
    );

const exportScreen = (json: any) =>
    (transformToDeviceJson(buildProject(json) as any) as any).start_up_screen;

describe("screen wallpaper", () => {
    it("colour-only: bg_image '' plus the transitional colour panel", () => {
        const screen = exportScreen(startUpScreen("#3F9350", ""));

        expect(screen.bg_color).toBe("#3F9350");
        // "" tells the firmware to draw bg_color and no wallpaper.
        expect(screen.bg_image).toBe("");
        expect(screen.bitmaps).toEqual([]);

        // TEMPORARY, removed once the firmware honours bg_image: the panel keeps
        // the colour visible on panels running today's firmware, which still
        // covers bg_color with its own wallpaper.
        const names = Object.keys(screen.widgets.StartUpScreen.children);
        expect(names[0]).toBe(BG_PANEL_CHILD_NAME);
        const panel = screen.widgets.StartUpScreen.children[BG_PANEL_CHILD_NAME];
        expect(panel.sub_type).toBe("panel");
        expect(panel.width).toBe(480);
        expect(panel.height).toBe(320);
        expect(panel.style.MAIN.DEFAULT.bg_color).toBe("#3F9350");
    });

    it("never puts a colour panel over a wallpaper", () => {
        // A custom colour AND a wallpaper: the panel must be suppressed by the
        // wallpaper, not by the theme-colour check.
        const screen = exportScreen(startUpScreen("#3F9350", "background"));

        expect(screen.bg_image).toBe("background");
        expect(screen.bitmaps).toContain("background");
        expect(screen.widgets.StartUpScreen.children[BG_PANEL_CHILD_NAME]).toBeUndefined();
        expect(Object.keys(screen.widgets.StartUpScreen.children)).toEqual(["Label1"]);
    });

    it("treats a missing bg_image as 'background' on import", () => {
        const project = buildProject(startUpScreen("#000000"));

        // The import panel carries the wallpaper as an LVGL bg image…
        const panel = project.userPages[0].components.find(
            (c: { type?: string; identifier?: string }) =>
                c.type === "LVGLPanelWidget" && !c.identifier
        );
        expect(panel).toBeDefined();
        expect(panel!.localStyles.definition.MAIN.DEFAULT).toEqual({
            bg_color: "#000000",
            bg_img_src: "background",
        });

        // …and the name is in the project's bitmap list, which is what
        // device-import step 4.5 iterates to call pullImage(name).
        expect(project.bitmaps.map((b: { name: string }) => b.name)).toContain("background");
    });

    it("does not add a second full-screen panel when one already exists", () => {
        const withPanel = startUpScreen("#3F9350", "", {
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
        expect(screen.bg_image).toBe("");
    });
});
