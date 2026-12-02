/**
 * `selected` must survive "load from device → deploy back" exactly.
 *
 * Reported from the field after "Reset Device UI" → re-import → deploy:
 *  - 5 of 15 screens were reported as changed with nothing edited. The only
 *    difference was `selected: 0` appearing on dropdowns/rollers the panel had
 *    configured without it (LVGL's own default is 0, but the model must not
 *    invent a property the device never sent).
 *  - the home screen's roller ("Fan on time") showed 4 Hours on the panel and
 *    came back as the first option, because the importer dropped the roller's
 *    `selected`.
 *
 * Both directions are pinned here.
 */
import { describe, expect, it } from "vitest";

import { transformToDeviceJson } from "../../../src/lib/t3-eez-studio/project-editor/build/firmware-export";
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

const screen = {
    fonts: [],
    bitmaps: [],
    widgets: {
        HomeScreen: {
            type: "Widget",
            sub_type: "screen",
            children: {
                FanOnTime: {
                    type: "Widget",
                    sub_type: "roller",
                    options: ["1 Hour", "2 Hours", "4 Hours", "8 Hours"],
                    selected: 2,
                },
                ModePick: {
                    type: "Widget",
                    sub_type: "dropdown",
                    options: ["Auto", "Cool", "Heat"],
                },
            },
        },
    },
};

const roundTrip = () =>
    (transformToDeviceJson(
        firmwareToProject([{ name: "home_screen", json: screen }] as any, device as any, meta as any) as any
    ) as any).home_screen;

describe("`selected` round trip", () => {
    it("keeps the panel's own selection", () => {
        const exported = roundTrip();
        const roller = exported.widgets.HomeScreen.children.FanOnTime;
        expect(roller.options).toEqual(["1 Hour", "2 Hours", "4 Hours", "8 Hours"]);
        expect(roller.selected).toBe(2);
    });

    it("does not invent a selection the panel did not send", () => {
        const exported = roundTrip();
        const dropdown = exported.widgets.HomeScreen.children.ModePick;
        expect(dropdown.options).toEqual(["Auto", "Cool", "Heat"]);
        expect("selected" in dropdown).toBe(false);
    });
});
