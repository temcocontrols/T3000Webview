import { describe, expect, it } from "vitest";
import { transformToDeviceJson } from "../../../src/lib/eez-studio/project-editor/build/firmware-export";

/**
 * Every widget must reach the device with an explicit `align`.
 *
 * The editor canvas and the WASM preview follow LVGL, whose "no alignment" means TOP-LEFT; the
 * device's JSON builder falls back to CENTER instead. A widget whose style carries no `align` — an
 * image dropped on the page and only positioned, say — therefore rendered in a different place on the
 * panel than in the editor (start_up_screen's arrow: `x_pos:26, y_pos:78` in the studio, centred on
 * the device). Exporting `top_left` for those widgets makes both sides agree without touching the
 * firmware, and it is a no-op for the 400+ widgets of a real project, which all carry an explicit
 * alignment already.
 */

const project = {
    settings: { general: { displayWidth: 480, displayHeight: 272, darkTheme: true } },
    fonts: [],
    bitmaps: [{ name: "rightarrow" }],
    userPages: [
        {
            name: "start_up_screen",
            components: [
                {
                    objID: "screen1",
                    type: "LVGLScreenWidget",
                    children: [
                        {
                            /* Positioned only, no style at all — the case that broke. */
                            objID: "i1",
                            type: "LVGLImageWidget",
                            identifier: "StartUpArrow",
                            left: 26,
                            top: 78,
                            width: 0,
                            height: 0,
                            image: "rightarrow",
                            pivotX: 0,
                            pivotY: 0,
                        },
                        {
                            /* An explicit alignment must survive untouched. */
                            objID: "l1",
                            type: "LVGLLabelWidget",
                            identifier: "StartUpTitle",
                            left: 0,
                            top: 110,
                            width: 0,
                            height: 0,
                            text: "Tstat - 11",
                            textType: "literal",
                            localStyles: {
                                definition: { MAIN: { DEFAULT: { align: "center" } } },
                            },
                        },
                    ],
                },
            ],
            connectionLines: [],
        },
    ],
};

describe("exported alignment", () => {
    const out = transformToDeviceJson(project as any);
    const root: any = Object.values(out["start_up_screen"].widgets)[0];

    it("gives a positioned-only widget top_left, so the device matches the editor", () => {
        const arrow = root.children["StartUpArrow"];
        expect(arrow).toBeDefined();
        expect(arrow.align).toBe("top_left");
        expect(arrow.x_pos).toBe(26);
        expect(arrow.y_pos).toBe(78);
    });

    it("keeps the alignment a widget actually declares", () => {
        const title = root.children["StartUpTitle"];
        expect(title.align).toBe("center");
        expect(title.style?.MAIN?.DEFAULT?.align).toBeUndefined();
    });

    it("never exports a leaf widget without an alignment", () => {
        const missing: string[] = [];
        const walk = (children: Record<string, any>) => {
            for (const [key, w] of Object.entries(children || {})) {
                if (!w || typeof w !== "object") continue;
                /* The screen envelope is not an aligned widget. */
                if (w.sub_type !== "screen" && typeof w.align !== "string") missing.push(key);
                if (w.children) walk(w.children);
            }
        };
        for (const screen of Object.values(out) as any[]) {
            walk(screen.widgets || {});
        }
        expect(missing).toEqual([]);
    });
});
