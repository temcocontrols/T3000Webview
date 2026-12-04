/**
 * native-state.ts — puts back exactly what the panel served.
 *
 * The importer rewrites the device JSON into an editor-friendly model
 * (identifier uniquification, injected LVGL defaults, resolved alignment), and
 * the exporter rebuilds the JSON from that model. Anything the model does not
 * carry is lost — that is how an untouched "load from device → deploy" turned
 * an 80 px `Arial80` into a nonexistent `lv_font_montserrat_48`, dropped
 * `scrollable`/`scrollbar_mode`, and baked `no_default_style` into explicit
 * properties.
 *
 * Making the exporter reconstruct every native detail is a losing game, so the
 * import records the screen exactly as it was served (`native`) plus a
 * signature of what the exporter produced at that moment. A deploy computes the
 * exporter output again and, when it is unchanged, emits the recorded native
 * JSON verbatim.
 *
 * Why compare the EXPORTER's output instead of the project model: an editor
 * save rewrites inline styles into project-level style references, regenerates
 * ids and re-measures content-sized boxes, so almost every field of the model
 * changes without the user touching anything. The exporter's output is stable
 * across those rewrites, so it is the only reliable "did the user change
 * something" signal.
 *
 * A mismatch (the user edited the screen) falls back to the normal transform.
 * The signature ignores the ORDER of the `fonts`/`bitmaps` tables: LVGL resolves
 * them by name, and insertion order varies with widget traversal.
 */

import { canonicalize, contentSignature } from "./deploy-manifest";

export const NATIVE_STATE_VERSION = 1;
/** Where the import keeps this snapshot, inside the project folder. */
export const NATIVE_STATE_FILE = "native-state.json";

export interface NativeScreenState {
    /** Screen JSON exactly as the device served it. */
    native: any;
    /** Signature of the exporter output at import time. */
    sig: string;
}

export interface NativeState {
    version: number;
    screens: Record<string, NativeScreenState>;
}

/** Order-insensitive screen signature (see the note about the tables above). */
export function screenSignature(screen: any): string {
    const copy = canonicalize(screen);
    if (Array.isArray(copy?.fonts)) {
        copy.fonts = [...copy.fonts].sort((a: any, b: any) =>
            String(a?.[0]).localeCompare(String(b?.[0]))
        );
    }
    if (Array.isArray(copy?.bitmaps)) {
        copy.bitmaps = [...copy.bitmaps].sort();
    }
    return contentSignature(JSON.stringify(copy));
}

/** Snapshot the device screens against the exporter output taken right now. */
export function buildNativeState(
    nativeScreens: { name: string; json: any }[],
    exported: Record<string, any>
): NativeState {
    const screens: Record<string, NativeScreenState> = {};
    for (const screen of nativeScreens) {
        const computed = exported[screen.name];
        if (!computed) continue;
        screens[screen.name] = { native: screen.json, sig: screenSignature(computed) };
    }
    return { version: NATIVE_STATE_VERSION, screens };
}

/**
 * Replace every screen whose export is unchanged since the import with the
 * JSON the device originally served. `restored` lists the screen names.
 */
export function restoreUntouchedScreens(
    exported: Record<string, any>,
    state: NativeState | null | undefined
): { screens: Record<string, any>; restored: string[] } {
    const screens: Record<string, any> = { ...exported };
    const restored: string[] = [];
    if (!state || state.version !== NATIVE_STATE_VERSION || !state.screens) {
        return { screens, restored };
    }
    for (const [name, entry] of Object.entries(state.screens)) {
        const computed = exported[name];
        if (!computed || !entry?.native) continue;
        if (screenSignature(computed) === entry.sig) {
            screens[name] = entry.native;
            restored.push(name);
        }
    }
    restored.sort();
    return { screens, restored };
}
