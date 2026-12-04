/**
 * LVGL 9 SVG renderer — the paint pipeline (dump → parse → render → patch).
 *
 * ADDITIVE: new file, and **dependency-free** (it imports only the pure renderer modules), so the
 * pipeline can be unit-tested without a WASM runtime or an editor.
 *
 * WHY THE MEMO IS INVALIDATED FROM OUTSIDE
 * ----------------------------------------
 * The rendered scene is `parseSceneDump(dumpText, lookup)`: the dump says what LVGL drew, and the
 * widget-model lookup adds the two things LVGL cannot know — a widget's image source (`img`) and its
 * design-time label text (`text`). The change detection, however, only ever compared the dump bytes.
 *
 * That gap is a real defect, not a micro-optimisation: the editor tears the page down and rebuilds it
 * on every model change, so the widget index is rebuilt too, and a rebuild that lands while the
 * runtime is still assigning `_lvglObj` maps only part of the scene. The next paint then changed what
 * the *scene* contained while leaving the dump byte-identical — the poll skipped the patch, and the
 * partial paint (widgets drawn without their bitmaps) stayed on screen until something else moved the
 * dump. In the designer that looks like "an unrelated PNG disappeared after I moved a widget, and a
 * different one disappears after the next edit".
 *
 * `invalidate()` is the missing signal: whoever rebuilds the lookup calls it, and the next frame
 * re-patches even though LVGL drew nothing new.
 */

import type { Scene } from "./scene";
import { parseSceneDump } from "./scene-dump";
import type { SceneDump, SceneWidgetLookup } from "./scene-dump";
import { renderScene } from "./svg-renderer";
import type { SvgSink } from "./svg-sink";
import { isSceneUnchanged, shouldDumpScene } from "./paint-policy";

/** Everything needed to turn one frame into SVG. */
export interface SvgPipeline {
    sink: SvgSink;
    dumper: SceneDump;
    lookup: SceneWidgetLookup;
    /** Development hook (`?svgStats=1`): called after each patch with the scene and the cost. */
    onPainted?: (scene: Scene, ms: number) => void;
    /**
     * Called when a paint attempt could not produce a scene. The caller decides what to show, but
     * it must be told: an empty design surface is otherwise indistinguishable from an empty page.
     * `paintable` distinguishes "the runtime is not ready yet" from "this will never work".
     */
    onPaintFailed?: (info: SvgPaintFailure) => void;
}

export interface SvgPaintFailure {
    reason: "no-root" | "no-module" | "not-booted" | "no-dump" | "bad-payload";
    /** True when the condition can resolve on its own (boot races). */
    transient: boolean;
    /** Consecutive failed attempts, so callers can debounce before showing anything. */
    attempts: number;
}

/**
 * The paint pipeline shared by both runtime flavours.
 *
 * Design mode only changes when the model changes, while the base runtime blits every animation
 * frame, so the scene is dumped+patched only when dirty or on the first frame after mount / page
 * switch.
 */
export class SvgPaintPipeline {
    private pipeline: SvgPipeline | undefined;
    private dirty = true;
    private needsPaint = true;
    /** Consecutive failed attempts; reset by any successful paint. */
    private failures = 0;
    /** When the last polled dump happened — `undefined` until the first paint. */
    private lastPollAt: number | undefined;
    /** The exact bytes last painted, so an unchanged scene never touches the DOM. */
    private lastDumpText: string | undefined;

    constructor(private readonly getRootPtr: () => number | undefined) {}

    attach(pipeline: SvgPipeline | undefined): void {
        this.pipeline = pipeline;
        this.dirty = true;
        this.failures = 0;
        this.lastDumpText = undefined;
        this.lastPollAt = undefined;
    }

    /** The widget model may have changed: repaint on the next frame. */
    markDirty(): void {
        this.dirty = true;
    }

    /**
     * What the same dump renders has changed although LVGL drew nothing new.
     *
     * The widget index feeds the scene (`img`, `text`), so a rebuild makes the previous paint stale
     * while the dump comparison would still call it unchanged — see the file header. Dropping the
     * memo is what makes the rebuild reach the DOM.
     */
    invalidate(): void {
        this.dirty = true;
        this.lastDumpText = undefined;
    }

    paint(): void {
        const pipeline = this.pipeline;
        if (!pipeline) {
            return;
        }
        const now = Date.now();
        if (
            !shouldDumpScene({
                dirty: this.dirty,
                needsPaint: this.needsPaint,
                now,
                lastPollAt: this.lastPollAt,
            })
        ) {
            return;
        }
        this.needsPaint = false;
        this.dirty = false;
        this.lastPollAt = now;

        try {
            // The LVGL screen pointer lives on the page and exists once WASM has booted — the same
            // moment the base class starts blitting.
            const rootPtr = this.getRootPtr();
            if (!rootPtr) {
                this.report(pipeline, "no-root", true);
                return;
            }
            // Why it failed is only diagnosable before the dump is attempted: a missing export and
            // a malformed payload are different problems with different remedies.
            const diagnosis = pipeline.dumper.diagnose();
            if (diagnosis !== "ok") {
                this.report(
                    pipeline,
                    diagnosis,
                    diagnosis === "no-module" || diagnosis === "not-booted"
                );
                return;
            }
            // One dump per paint: the text is compared against the last painted one, and parsed only
            // when it actually differs.
            const dumpText = pipeline.dumper.dump(rootPtr);
            const scene = dumpText
                ? parseSceneDump(dumpText, pipeline.lookup)
                : undefined;
            if (!dumpText || !scene) {
                // Dump unavailable (runtime built without it, or a malformed payload). Leave what is
                // on screen rather than clearing it, and retry on the next dirty frame.
                this.report(pipeline, "bad-payload", false);
                return;
            }
            if (isSceneUnchanged(this.lastDumpText, dumpText)) {
                // Polled, nothing moved: no DOM work at all.
                this.failures = 0;
                return;
            }
            const started = Date.now();
            pipeline.sink.update(renderScene(scene));
            pipeline.sink.clearNotice();
            this.lastDumpText = dumpText;
            this.failures = 0;
            if (pipeline.onPainted) {
                pipeline.onPainted(scene, Date.now() - started);
            }
        } catch {
            // Runs inside the base `tick`'s try block, whose catch is silent, so a failure must not
            // escape here; retry on the next frame instead.
            this.report(pipeline, "bad-payload", false);
        }
    }

    /** Remember that the frame could not be painted and ask for another try next frame. */
    private report(
        pipeline: SvgPipeline,
        reason: SvgPaintFailure["reason"],
        transient: boolean
    ): void {
        this.needsPaint = true;
        this.failures += 1;
        if (pipeline.onPaintFailed) {
            pipeline.onPaintFailed({
                reason,
                transient,
                attempts: this.failures,
            });
        }
    }
}
