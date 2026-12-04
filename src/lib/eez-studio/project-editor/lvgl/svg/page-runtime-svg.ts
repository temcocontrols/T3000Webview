/**
 * LVGL 9 SVG renderer — runtime subclasses (P3).
 *
 * ADDITIVE: new file. `lvgl/page-runtime.ts` is **not** modified — the base classes are extended.
 *
 * Subclassing is the safe seam because existing code tests identity with `instanceof` against
 * these classes, and a subclass satisfies every check:
 *   - `lvgl/widget-common.tsx:70`  `runtime instanceof ProjectEditor.LVGLPageEditorRuntimeClass`
 *   - `widgets/Keyboard.tsx:234`   `code.pageRuntime instanceof LVGLPageViewerRuntime`
 *   - the base class itself: `page-runtime.ts:554` (`this instanceof LVGLPageViewerRuntime`) and
 *     `:587` (`this instanceof LVGLNonActivePageViewerRuntime`)
 *
 * The subclasses own exactly one thing: turning a frame into SVG (dump → render → patch). The base
 * still boots WASM, builds the widget tree and drives the requestAnimationFrame loop, which is what
 * keeps layout truth identical to the canvas path.
 *
 * IMPORTANT: this module imports the app's runtime classes, so it must be reached through the
 * `project-editor/...` alias (present in the app build, absent from the stock vitest config). The
 * pure renderer in `svg-renderer.ts` has no such dependency and is unit-tested separately.
 */

import {
    LVGLNonActivePageViewerRuntime,
    LVGLPageEditorRuntime,
} from "project-editor/lvgl/page-runtime";
import type { Page } from "project-editor/features/page/page";
import type { IFlowContext } from "project-editor/flow/flow-interfaces";
import { SvgPaintPipeline } from "./svg-paint";
import type { SvgPipeline } from "./svg-paint";

function lvglRootPtr(page: Page): number | undefined {
    return (page as unknown as { _lvglObj?: number })._lvglObj;
}

/** Design-time editor runtime that paints the scene as SVG instead of blitting pixels. */
export class LVGLSvgPageEditorRuntime extends LVGLPageEditorRuntime {
    private readonly svgPaint = new SvgPaintPipeline(() => lvglRootPtr(this.page));

    constructor(
        page: Page,
        ctx: CanvasRenderingContext2D,
        flowContext: IFlowContext
    ) {
        super(page, ctx, flowContext);
    }

    attachSvgPipeline(pipeline: SvgPipeline | undefined): void {
        this.svgPaint.attach(pipeline);
    }

    markDirty(): void {
        this.svgPaint.markDirty();
    }

    /**
     * The same LVGL dump now renders differently (the widget index was rebuilt), so the next frame
     * must re-patch even though nothing moved.
     */
    repaintScene(): void {
        this.svgPaint.invalidate();
    }

    /** Called by the proxy context when the base runtime completes a frame. */
    paintScene(): void {
        this.svgPaint.paint();
    }
}

/** Non-active page of the same project (rendered off to the side, never focused). */
export class LVGLSvgNonActivePageViewerRuntime extends LVGLNonActivePageViewerRuntime {
    private readonly svgPaint = new SvgPaintPipeline(() => lvglRootPtr(this.page));

    constructor(
        page: Page,
        displayWidth: number,
        displayHeight: number,
        ctx: CanvasRenderingContext2D
    ) {
        super(page, displayWidth, displayHeight, ctx);
    }

    attachSvgPipeline(pipeline: SvgPipeline | undefined): void {
        this.svgPaint.attach(pipeline);
    }

    markDirty(): void {
        this.svgPaint.markDirty();
    }

    /** See `LVGLSvgPageEditorRuntime.repaintScene`. */
    repaintScene(): void {
        this.svgPaint.invalidate();
    }

    paintScene(): void {
        this.svgPaint.paint();
    }
}
