import { afterEach, describe, expect, it, vi } from "vitest";
import { buildWidgetLookup } from "../../../src/lib/eez-studio/project-editor/lvgl/svg/widget-lookup";

/**
 * The designer's disappearing-bitmap bug, at the level it actually happens.
 *
 * A widget's PNG comes from the widget model through this index — the LVGL dump cannot see it — so
 * every way the model read can go wrong shows up as "an unrelated image vanished and only a page
 * switch brings it back":
 *
 *   - the asset map was filled once, while the project's bitmaps were still incomplete;
 *   - the per-pointer info was computed once, before the widget record carried its image;
 *   - the pointer map was built before the runtime assigned `_lvglObj`.
 *
 * These tests pin the self-healing behaviour of each of those (asset misses are retried, info is
 * recomputed per lookup, unknown pointers trigger a throttled rebuild).
 */

const BITMAP = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==";
const OTHER_BITMAP = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAE=";

interface FakeBitmap {
    name: string;
    object: { image?: string };
}

/** A page/project pair, mutable so a test can play the "model was not ready yet" card. */
function makeWorld() {
    const widget = {
        _lvglObj: 200 as number | undefined,
        type: "LVGLImgbuttonWidget",
        name: "fan_button",
        image: "fan_auto_new" as string | undefined,
    };
    const bitmaps: FakeBitmap[] = [{ name: "fan_auto_new", object: { image: BITMAP } }];
    const page = { _lvglWidgets: [widget] };
    const project = {
        _assets: {
            maps: {
                name: {
                    getAllObjectsOfType: (type: string) =>
                        type === "bitmaps" ? bitmaps : [],
                },
            },
        },
    };
    return {
        widget,
        bitmaps,
        page,
        project,
        index: () =>
            buildWidgetLookup(page as never, project, () => "object-id"),
    };
}

afterEach(() => {
    vi.useRealTimers();
});

describe("widget lookup", () => {
    it("resolves a widget's bitmap to the asset's data URI", () => {
        const world = makeWorld();
        const { lookup } = world.index();

        expect(lookup(200)?.img?.srcId).toBe(BITMAP);
    });

    it("retries the asset map when a name was missing the first time it was asked", () => {
        vi.useFakeTimers();
        vi.setSystemTime(0);

        const world = makeWorld();
        // The project's bitmap assets are still being registered when the surface first paints: one
        // bitmap is already there, which is what makes this a *partial* map (and therefore a
        // poisoned one, if a miss were remembered).
        world.bitmaps.length = 0;
        world.bitmaps.push({ name: "rightarrow", object: { image: OTHER_BITMAP } });
        const { lookup } = world.index();
        expect(lookup(200)?.img).toBeUndefined();

        // The assets arrive a moment later — without a page switch the bitmap must still come back.
        world.bitmaps.push({ name: "fan_auto_new", object: { image: BITMAP } });
        vi.setSystemTime(1000);

        expect(lookup(200)?.img?.srcId).toBe(BITMAP);
    });

    it("does not re-read the asset list on every paint for a name that really is missing", () => {
        vi.useFakeTimers();
        vi.setSystemTime(0);

        const world = makeWorld();
        const reads = vi.spyOn(
            world.project._assets.maps.name,
            "getAllObjectsOfType"
        );
        world.widget.image = "not-in-this-project";
        const { lookup } = world.index();

        // A poll every 250 ms for two seconds: at most one read per ASSET_MISS_REFILL_MS (500 ms).
        for (let t = 0; t <= 2000; t += 250) {
            vi.setSystemTime(t);
            expect(lookup(200)?.img).toBeUndefined();
        }

        expect(reads.mock.calls.length).toBeLessThanOrEqual(5);
    });

    it("picks up a widget image that the record only carries after the first build", () => {
        const world = makeWorld();
        world.widget.image = undefined;
        const { lookup } = world.index();
        expect(lookup(200)?.img).toBeUndefined();

        // The property panel writes the asset name; the next paint must see it without a rebuild.
        world.widget.image = "fan_auto_new";
        expect(lookup(200)?.img?.srcId).toBe(BITMAP);
    });

    it("rebuilds the pointer map when the runtime re-creates its objects", () => {
        vi.useFakeTimers();
        vi.setSystemTime(0);

        const world = makeWorld();
        const { lookup } = world.index();
        expect(lookup(200)?.img?.srcId).toBe(BITMAP);

        // A move re-creates the LVGL tree: new pointer, same widget.
        world.widget._lvglObj = 240;
        vi.setSystemTime(500);

        expect(lookup(240)?.img?.srcId).toBe(BITMAP);
        expect(lookup(200)).toBeUndefined();
    });

    it("maps flow object ids alongside the pointers", () => {
        const world = makeWorld();
        const { lookup, flowObjectIds } = world.index();
        lookup(200);

        expect(flowObjectIds.get(200)).toBe("object-id");
    });

    it("carries the label text of an imgbutton", () => {
        const world = makeWorld();
        world.widget.type = "LVGLLabelWidget";
        (world.widget as { text?: string }).text = "WiFi";
        const { lookup } = world.index();

        expect(lookup(200)?.text?.str).toBe("WiFi");
    });

    it("resolves a second bitmap after the asset map grows", () => {
        vi.useFakeTimers();
        vi.setSystemTime(0);

        const world = makeWorld();
        const { lookup } = world.index();
        lookup(200);

        world.bitmaps.push({ name: "rightarrow", object: { image: OTHER_BITMAP } });
        world.widget.image = "rightarrow";
        vi.setSystemTime(1000);

        expect(lookup(200)?.img?.srcId).toBe(OTHER_BITMAP);
    });
});
