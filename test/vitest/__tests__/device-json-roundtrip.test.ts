/**
 * Offline deploy-contract test: the 13 screens the firmware ships in its own
 * build (`temco_dynamic_display/DefaultScreens`) must survive
 * firmwareToProject() → transformToDeviceJson() as *drawable* trees.
 *
 * The fixtures are byte copies of the firmware's DefaultScreens. They are the
 * only executable spec of the UI that does not need hardware: the firmware's
 * own auditors (tools/dump_screens.py + tools/audit_render.py) compare rendered
 * geometry and therefore cannot run without a board.
 *
 * What is asserted, per screen:
 *   - the exporter emits exactly one screen object with the expected widget count
 *     (catches widgets silently dropped or invented on the way out)
 *   - widgets that kept their name kept their sub_type
 *   - the exported tree has no dangling references: every `align_to` target and
 *     every action `target` names a widget that exists on that screen
 *
 * What is deliberately NOT asserted:
 *   - geometry. The device file declares authored values while the exporter
 *     emits resolved ones (flex placement, align chains), so x/y/width/height
 *     legitimately differ. Rendered geometry is audit_render.py's job.
 *   - widget names for imported screens. The loader uniquifies identifiers and
 *     the exporter restores them, which is lossy for a few labels
 *     (main_menu `label6` → `Label62`); names stay consistent within the screen,
 *     which the dangling-reference check proves.
 *   - child order. This one matters, because on the device child order is LVGL
 *     z-order (see tools/gen_json_from_c.py: keys are emitted in C creation
 *     order). The loader deliberately pulls `hidden` widgets out and pushes them
 *     last — firmware-loader.ts, "hidden widgets ... must render ON TOP" — so 2
 *     of the 13 screens (home_screen, time) come back in a different order than
 *     the device file. That is intended normalisation for popups, not drift, so
 *     asserting order here would lock in the wrong behaviour.
 */
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

import { firmwareToProject } from "../../../src/lib/t3-eez-studio/project-editor/build/firmware-loader";
import { transformToDeviceJson } from "../../../src/lib/t3-eez-studio/project-editor/build/firmware-export";

/** vitest runs from the project root; `import.meta.url` is not a file URL here. */
const FIXTURES = path.resolve(process.cwd(), "test/vitest/fixtures/defaultScreens");

/**
 * Widgets the exporter must emit per screen, screen root included.
 * A change here means the round-trip gained or lost a widget — re-verify in the
 * EEZ editor before updating the number.
 */
const EXPECTED_WIDGET_COUNTS: Record<string, number> = {
    ddns_screen: 11,
    holiday_calender_screen: 7,
    home_screen: 54,
    main_menu: 28,
    network_config: 33,
    parameters: 8,
    protocols: 21,
    // The device's single `Panel8` becomes the editor's per-entry
    // ScheduleEditPanel1..5, so the count is one lower than the device file.
    schedule_edit_screen: 101,
    schedule_screen: 59,
    start_up_screen: 3,
    time: 34,
    wifi_config: 18,
    wireguard_screen: 17,
};

interface WidgetNode {
    name: string;
    path: string;
    widget: Record<string, any>;
}

/** Flatten a `widgets` map into { name, path, widget } entries, depth first. */
function flatten(widgets: Record<string, any> | undefined, prefix = ""): WidgetNode[] {
    const out: WidgetNode[] = [];
    for (const [name, widget] of Object.entries<any>(widgets || {})) {
        const widgetPath = `${prefix}${name}`;
        out.push({ name, path: widgetPath, widget });
        out.push(...flatten(widget?.children, `${widgetPath}/`));
    }
    return out;
}

/** References that must resolve to a widget on the same screen. */
function danglingReferences(nodes: WidgetNode[]): string[] {
    const names = new Set(nodes.map((n) => n.name));
    const bad: string[] = [];

    for (const { path: p, widget } of nodes) {
        const alignTo = widget.align_to;
        const target = typeof alignTo === "string" ? alignTo : alignTo?.target;
        if (target && !names.has(target)) bad.push(`${p}: align_to -> ${target}`);

        for (const [event, body] of Object.entries<any>(widget.events || {})) {
            for (const action of body?.actions || []) {
                if (action?.action === "screen_change") continue;
                const ref = action?.target;
                if (ref && !names.has(ref)) bad.push(`${p}: ${event} ${action.action} -> ${ref}`);
            }
        }
    }
    return bad;
}

const fixtureFiles = fs
    .readdirSync(FIXTURES)
    .filter((f) => f.endsWith(".json"))
    .sort();

function load(screenName: string) {
    const fixture = JSON.parse(
        fs.readFileSync(path.join(FIXTURES, `${screenName}.json`), "utf8")
    ) as Record<string, any>;
    const project = firmwareToProject([{ name: screenName, json: fixture }], {
        panel_name: "Round-trip fixture",
        serial_number: 1,
    });
    const exported = transformToDeviceJson(project) as Record<string, any>;
    return { fixture, exported };
}

describe("default screen JSON round-trip (load from device → export for device)", () => {
    it("ships all 13 default screens as fixtures", () => {
        expect(fixtureFiles).toHaveLength(13);
        expect(Object.keys(EXPECTED_WIDGET_COUNTS).sort()).toEqual(
            fixtureFiles.map((f) => f.replace(/\.json$/, "")).sort()
        );
    });

    for (const file of fixtureFiles) {
        const screenName = file.replace(/\.json$/, "");

        it(`${screenName} exports drawable`, () => {
            const { fixture, exported } = load(screenName);

            // Exactly one screen, named after the fixture.
            expect(Object.keys(exported)).toEqual([screenName]);
            const screen = exported[screenName];
            expect(screen?.widgets, "exporter produced a screen with no widgets").toBeTruthy();

            const nodes = flatten(screen.widgets);
            expect(
                nodes.length,
                `widget count changed (fixture declares ${flatten(fixture.widgets).length})`
            ).toBe(EXPECTED_WIDGET_COUNTS[screenName]);

            // Every widget the exporter emits has to be something LVGL can draw.
            for (const { path: p, widget } of nodes) {
                expect(typeof widget.sub_type, `${p} has no sub_type`).toBe("string");
            }

            // Widgets that kept their name must have kept their type.
            const fixtureTypes = new Map(
                flatten(fixture.widgets).map((n) => [n.name, n.widget.sub_type])
            );
            for (const { name, path: p, widget } of nodes) {
                const original = fixtureTypes.get(name);
                if (original) {
                    expect(widget.sub_type, `${p} changed sub_type`).toBe(original);
                }
            }

            expect(danglingReferences(nodes), "exported tree has unresolved references").toEqual([]);
        });
    }
});

function flattenComponents(
    comps: Record<string, any>[] | undefined,
    acc: Record<string, any>[] = []
) {
    for (const comp of comps || []) {
        acc.push(comp);
        flattenComponents(comp.children, acc);
    }
    return acc;
}

/** Import one device screen and return its components, flattened. */
function importScreen(name: string, screenJson: Record<string, any>) {
    const project = firmwareToProject([{ name, json: screenJson }], {
        panel_name: "Fixture",
        serial_number: 1
    }) as Record<string, any>;
    return flattenComponents(
        project.userPages.find((p: any) => p.name === name)?.components
    );
}

/** Import one of the DefaultScreens fixtures. */
function page(name: string) {
    const fixture = JSON.parse(
        fs.readFileSync(path.join(FIXTURES, `${name}.json`), "utf8")
    );
    return importScreen(name, fixture);
}

/**
 * Two device widget properties have no direct firmware counterpart and used to
 * open with a red check in EEZ Studio:
 *
 *   wifi_config             → `"Textarea": "SSIDText" not found.`
 *   holiday_calender_screen → `Invalid year`
 *
 * Neither is import data loss. `textarea` is an identifier reference in EEZ but
 * a plain widget name on the device, and the calendar date fields are absent on
 * purpose — the firmware pins the date only when today_year/month are positive
 * (ui_json_render.c, "calendar").
 */
describe("imported widget references", () => {
    it("binds a keyboard to the textarea's identifier, not its firmware name", () => {
        const comps = page("wifi_config");
        const keyboard = comps.find((c) => c.type === "LVGLKeyboardWidget");
        expect(keyboard, "wifi_config has no keyboard").toBeTruthy();
        expect(keyboard.textarea, "keyboard lost its textarea binding").toBeTruthy();
        expect(keyboard.textarea).not.toBe("SSIDText");
        expect(
            comps.find((c) => c.identifier === keyboard.textarea)?.type,
            "keyboard.textarea does not resolve to a Textarea identifier"
        ).toBe("LVGLTextareaWidget");
    });

    it("leaves the calendar date unset instead of inventing one", () => {
        const comps = page("holiday_calender_screen");
        const calendar = comps.find((c) => c.type === "LVGLCalendarWidget");
        expect(calendar, "holiday_calender_screen has no calendar").toBeTruthy();
        // Inventing today_* would pin the device's calendar to that month,
        // because the renderer calls set_showed_date only when they are > 0.
        expect(calendar.todayYear).toBeUndefined();
        expect(calendar.todayMonth).toBeUndefined();
        expect(calendar.todayDay).toBeUndefined();
    });

    it("resolves align_to against its target instead of the screen corner", () => {
        const comps = page("home_screen");
        const byIdentifier = (identifier: string) =>
            comps.find((c) => c.identifier === identifier);

        const mode = byIdentifier("mode_btn");
        const occ = byIdentifier("occ_timer_label");
        expect(mode, "home_screen has no ModeBtn").toBeTruthy();
        expect(occ, "home_screen has no OccTimerLabel").toBeTruthy();

        // ModeBtn is `align: left_mid, x:5 y:90` on the 480x320 page, i.e. at
        // (5, 235); OccTimerLabel is `align_to ModeBtn out_top_left +2,-4`, so
        // it sits just above the button rather than at (0,0).
        expect(occ.left).toBe(7);
        expect(occ.top).toBeGreaterThan(190);
        expect(occ.top).toBeLessThan(235);

        // Both stack above the timer, left-aligned with it.
        for (const identifier of ["co2_label", "tvoc_label"]) {
            const label = byIdentifier(identifier);
            expect(label, `home_screen has no ${identifier}`).toBeTruthy();
            expect(label.top).toBeLessThan(occ.top);
            expect(label.left).toBe(occ.left);
        }
    });
});

/**
 * A device container describes its layout in LVGL terms — `flex_flow`,
 * `flex_main`, `flex_cross`, and padding/gap in the style — and the device runs
 * it through lv_obj_set_flex_*. The importer used to ignore everything but
 * pad_top/pad_left and pack children 2px apart, so a centred container rendered
 * flush left with all its spare space on the right (the IR Blaster slot list,
 * and the action row on the slot detail screen).
 */
describe("flex containers", () => {
    const box = (
        name: string,
        width: number,
        height: number,
        extra: Record<string, any> = {}
    ) => ({
        sub_type: "button",
        type: "Widget",
        text_type: "literal",
        width,
        height,
        x_pos: 0,
        y_pos: 0,
        obj_text: "",
        ...extra
    });

    const container = (
        width: number,
        height: number,
        flex: Record<string, any>,
        pad: Record<string, any>,
        children: Record<string, any>
    ) => ({
        sub_type: "panel",
        type: "Widget",
        text_type: "literal",
        width,
        height,
        x_pos: 0,
        y_pos: 0,
        obj_text: "",
        ...flex,
        style: { MAIN: { DEFAULT: { bg_opa: 0, border_side: "none", ...pad } } },
        children
    });

    const screen = (children: Record<string, any>) => ({
        bg_color: "#000000",
        bitmaps: [],
        fonts: [["lv_font_montserrat_18", 18]],
        widgets: {
            TestScreen: {
                sub_type: "screen",
                type: "Widget",
                text_type: "literal",
                width: 480,
                height: 320,
                x_pos: 0,
                y_pos: 0,
                obj_text: "",
                children
            }
        }
    });

    /** ir_blaster_screen's SlotList: column, cross CENTER, pad_all 4, pad_row 6. */
    it("centres the cross axis of a column and honours pad_all/pad_row", () => {
        const comps = importScreen(
            "flex_column",
            screen({
                SlotList: container(
                    460,
                    250,
                    {
                        align: "bottom_mid",
                        y_pos: -4,
                        flex_flow: "column",
                        flex_main: "start",
                        flex_cross: "center",
                        flex_track: "center"
                    },
                    { pad_all: 4, pad_row: 6, pad_column: 6 },
                    {
                        Slot0: box("Slot0", 344, 36, { align: "top_mid" }),
                        Slot1: box("Slot1", 344, 36, { align: "top_mid" })
                    }
                )
            })
        );

        const slots = comps.filter((c) => /^slot\d$/.test(c.identifier));
        expect(slots).toHaveLength(2);
        // 460 wide, pad 4 each side, 344 wide child -> 4 + (452-344)/2 = 58
        expect(slots[0].left).toBe(58);
        expect(slots[1].left).toBe(58);
        // first row at pad_top, next one 36 + pad_row(6) lower
        expect(slots[0].top).toBe(4);
        expect(slots[1].top).toBe(46);
    });

    /** ir_slot_detail_screen's ActionRow: row, main CENTER, three 130x32 buttons. */
    it("centres the main axis of a row and honours pad_column", () => {
        const comps = importScreen(
            "flex_row",
            screen({
                ActionRow: container(
                    460,
                    48,
                    { flex_flow: "row", flex_main: "center", flex_cross: "center" },
                    { pad_all: 4, pad_row: 6, pad_column: 6 },
                    {
                        AddCustom: box("AddCustom", 130, 32),
                        RenameSlot: box("RenameSlot", 130, 32),
                        ClearSlot: box("ClearSlot", 130, 32)
                    }
                )
            })
        );

        const buttons = comps.filter((c) =>
            ["add_custom", "rename_slot", "clear_slot"].includes(c.identifier)
        );
        expect(buttons).toHaveLength(3);
        // 390 of content + 2 gaps of 6 = 402 in a 452 box -> 25 left over, 25/2
        expect(buttons.map((b) => b.left)).toEqual([29, 165, 301]);
        // cross axis centred in the 40px content box
        expect(buttons.map((b) => b.top)).toEqual([8, 8, 8]);
    });
});
