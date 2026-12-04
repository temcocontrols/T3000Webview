import { afterEach, describe, expect, it, vi } from "vitest";
import { SvgPaintPipeline } from "../../../src/lib/eez-studio/project-editor/lvgl/svg/svg-paint";
import type { SvgPipeline } from "../../../src/lib/eez-studio/project-editor/lvgl/svg/svg-paint";
import type {
    SceneDump,
    SceneWidgetInfo,
} from "../../../src/lib/eez-studio/project-editor/lvgl/svg/scene-dump";
import type { RenderOutput } from "../../../src/lib/eez-studio/project-editor/lvgl/svg/svg-sink";
import type { SvgSink } from "../../../src/lib/eez-studio/project-editor/lvgl/svg/svg-sink";

/**
 * A moved widget (or an edited label) makes the editor tear the LVGL page down and rebuild it, which
 * also rebuilds the widget index. A widget's bitmap source lives in that index — the LVGL dump cannot
 * see it — so for as long as the rebuild was invisible to the paint memo, the frame painted with the
 * stale index stayed on screen: bitmaps missing on unrelated widgets, a different set missing after
 * the next edit. These tests pin the missing signal down.
 */

const BITMAP = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==";

/** One image widget (ptr 200) inside the screen (ptr 100). */
const DUMP = JSON.stringify({
    sceneVersion: 1,
    width: 480,
    height: 320,
    rootPtr: 100,
    objects: [
        {
            ptr: 100,
            parentPtr: 0,
            index: 0,
            area: { x: 0, y: 0, w: 480, h: 320 },
            parts: [{ p: 0, bgColor: 0x000000, bgOpa: 255 }],
        },
        {
            ptr: 200,
            parentPtr: 100,
            index: 0,
            area: { x: 10, y: 20, w: 40, h: 40 },
            imgW: 40,
            imgH: 40,
            parts: [{ p: 0, bgOpa: 0 }],
        },
    ],
});

function imageNodes(output: RenderOutput): number {
    let count = 0;
    const walk = (nodes: RenderOutput["roots"]): void => {
        for (const node of nodes) {
            if (node.tag === "image") {
                count += 1;
            }
            if (node.children) {
                walk(node.children);
            }
        }
    };
    walk(output.roots);
    return count;
}

function createPipeline(initialLookup: (ptr: number) => SceneWidgetInfo | undefined) {
    const patches: RenderOutput[] = [];
    let lookup = initialLookup;

    const sink = {
        update: (output: RenderOutput) => {
            patches.push(output);
        },
        clearNotice: () => undefined,
    };

    const dumper = {
        // A constant dump: LVGL drew nothing new between the two paints, which is exactly the
        // situation the memo is there for and exactly where the rebuild used to be lost.
        diagnose: () => "ok" as const,
        dump: () => DUMP,
    };

    const pipeline = new SvgPaintPipeline(() => 100);
    pipeline.attach({
        sink: sink as unknown as SvgSink,
        dumper: dumper as unknown as SceneDump,
        lookup: ptr => lookup(ptr),
    } satisfies SvgPipeline);

    return {
        pipeline,
        patches,
        /** Swap in the index the editor builds after the page is re-created. */
        rebuildLookup: (next: (ptr: number) => SceneWidgetInfo | undefined) => {
            lookup = next;
        },
    };
}

const WITH_IMAGE = (ptr: number): SceneWidgetInfo | undefined =>
    ptr === 200 ? { type: "image", img: { srcId: BITMAP, naturalWidth: 40, naturalHeight: 40 } } : {};

const WITHOUT_IMAGE = (ptr: number): SceneWidgetInfo | undefined =>
    ptr === 200 ? { type: "image" } : {};

afterEach(() => {
    vi.useRealTimers();
});

describe("svg paint pipeline", () => {
    it("draws the widget's bitmap when the index knows it", () => {
        const { pipeline, patches } = createPipeline(WITH_IMAGE);

        pipeline.paint();

        expect(patches).toHaveLength(1);
        expect(imageNodes(patches[0])).toBe(1);
    });

    it("paints a widget without its bitmap when the index has not mapped it yet", () => {
        const { pipeline, patches } = createPipeline(WITHOUT_IMAGE);

        pipeline.paint();

        expect(patches).toHaveLength(1);
        expect(imageNodes(patches[0])).toBe(0);
    });

    it("repaints after the index is rebuilt, even though the LVGL dump is unchanged", () => {
        vi.useFakeTimers();
        vi.setSystemTime(0);

        const { pipeline, patches, rebuildLookup } = createPipeline(WITHOUT_IMAGE);
        pipeline.paint();
        expect(imageNodes(patches[0])).toBe(0);

        // The editor rebuilds the index (new page → new `_lvglObj` pointers → a second pass maps the
        // widgets the first pass missed) but LVGL still draws the same scene.
        vi.setSystemTime(1000);
        rebuildLookup(WITH_IMAGE);

        // Polled, nothing moved: the memo alone would leave the bitmap missing.
        pipeline.paint();
        expect(patches).toHaveLength(1);

        // The rebuild is the signal that what the dump *renders* has changed.
        pipeline.invalidate();
        pipeline.paint();

        expect(patches).toHaveLength(2);
        expect(imageNodes(patches[1])).toBe(1);
    });

    it("keeps the memo for an unchanged scene, so idle polls never touch the DOM", () => {
        vi.useFakeTimers();
        vi.setSystemTime(0);

        const { pipeline, patches } = createPipeline(WITH_IMAGE);
        pipeline.paint();
        vi.setSystemTime(1000);
        pipeline.paint();
        vi.setSystemTime(2000);
        pipeline.paint();

        expect(patches).toHaveLength(1);
    });
});
