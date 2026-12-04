import { describe, expect, it } from "vitest";
import { parseSceneDump } from "../../../src/lib/eez-studio/project-editor/lvgl/svg/scene-dump";
import type { SceneWidgetInfo } from "../../../src/lib/eez-studio/project-editor/lvgl/svg/scene-dump";
import { renderScene } from "../../../src/lib/eez-studio/project-editor/lvgl/svg/svg-renderer";
import {
    SvgSink,
    createSvgRoot,
} from "../../../src/lib/eez-studio/project-editor/lvgl/svg/svg-sink";

/**
 * "I moved one button and other widgets' PNGs disappeared."
 *
 * The sink is what actually decides whether an <image> survives a patch, so the check has to be made
 * against the DOM after two patches: a scene where one object moved and every other object is
 * unchanged must still contain exactly one <image> per image widget — no element stolen by a key
 * collision, no stale child left behind, nothing dropped because its parent was re-created.
 */

const BITMAPS = [
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB",
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAAC",
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAMAAAAD",
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAQAAAAE",
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAUAAAAF",
];

const DIMS = { w: 480, h: 320 };

/** Screen + four image buttons + the one that gets dragged. */
function dump(movedX: number): string {
    const object = (ptr: number, x: number, y: number) => ({
        ptr,
        parentPtr: 100,
        index: ptr,
        area: { x, y, w: 40, h: 40 },
        imgW: 40,
        imgH: 40,
        parts: [{ p: 0, bgOpa: 0 }],
    });
    return JSON.stringify({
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
            object(201, 10, 10),
            object(202, 60, 10),
            object(203, 110, 10),
            object(204, 160, 10),
            object(205, movedX, 200),
        ],
    });
}

const lookups: Record<number, SceneWidgetInfo> = {};
[201, 202, 203, 204, 205].forEach((ptr, i) => {
    lookups[ptr] = {
        type: "imgbutton",
        img: { srcId: BITMAPS[i], naturalWidth: 40, naturalHeight: 40 },
    };
});

const lookup = (ptr: number): SceneWidgetInfo | undefined => lookups[ptr];

describe("svg sink patches", () => {
    it("keeps every image when one object moves", () => {
        const svg = createSvgRoot(DIMS);
        const sink = new SvgSink(svg, DIMS);

        sink.update(renderScene(parseSceneDump(dump(160), lookup)!));
        const imagesBefore = svg.querySelectorAll("image");
        expect(imagesBefore).toHaveLength(5);
        const hrefsBefore = Array.from(imagesBefore).map(node => node.getAttribute("href"));

        // The drag: one widget moved, everything else is identical.
        const after = parseSceneDump(dump(200), lookup)!;
        sink.update(renderScene(after));

        const imagesAfter = svg.querySelectorAll("image");
        expect(imagesAfter).toHaveLength(5);
        // Same five bitmaps, in the same order: a move must not disturb its neighbours.
        expect(Array.from(imagesAfter).map(node => node.getAttribute("href"))).toEqual(
            hrefsBefore
        );
        // ...and the moved widget really did move.
        const moved = after.objects.find(object => object.ptr === 205)!;
        expect(moved.area.x).toBe(200);
    });

    it("adds an image back when a widget the index lost becomes resolvable again", () => {
        const svg = createSvgRoot(DIMS);
        const sink = new SvgSink(svg, DIMS);

        // First paint: the index has not mapped widget 205 yet (pointer churn after a re-create).
        const partial = (ptr: number): SceneWidgetInfo | undefined =>
            ptr === 205 ? undefined : lookups[ptr];
        sink.update(renderScene(parseSceneDump(dump(160), partial)!));
        expect(svg.querySelectorAll("image")).toHaveLength(4);

        // Rebuilt index, same LVGL scene.
        sink.update(renderScene(parseSceneDump(dump(160), lookup)!));
        expect(svg.querySelectorAll("image")).toHaveLength(5);
    });
});
