/**
 * font-fallback.ts — pick a preview font for a device font we cannot rasterize.
 *
 * A panel can carry its own compiled fonts: the TSTAT11's `Arial80` is
 * `ui_font_Arial80` in the firmware (arial.ttf at 80 px, digits + '.' only). The
 * imported project keeps that name — it is what the panel needs — but the
 * project has no LVGL binary and no TTF for it, so the WASM preview cannot
 * rasterize it and LVGL draws with the tiny default font.
 *
 * The editor then looks wrong even though the deploy is correct. This helper
 * picks the nearest MONTSERRAT size compiled into the preview runtime so the
 * text is shown at a comparable scale. It only affects rendering: the exported
 * `text_font` keeps the device name.
 *
 * Kept free of imports so it is trivially unit-testable.
 */

/** `"MONTSERRAT_48"` → 48; anything else → 0. */
export function builtinFontSize(name: string): number {
    const m = /^MONTSERRAT_(\d+)$/.exec(name || "");
    return m ? Number(m[1]) : 0;
}

/** Any size embedded in a font name: `"Arial80"` → 80, `"ROBOTO_16"` → 16. */
export function fontSizeFromName(name: string): number {
    const m = /(\d+)/.exec(name || "");
    return m ? Number(m[1]) : 0;
}

/**
 * Built-in font names ordered by how close their size is to `size` (nearest
 * first). Names that are not `MONTSERRAT_<n>` are ignored, so callers can pass
 * the runtime's whole built-in list.
 */
export function closestBuiltinFontNames(size: number, available: string[]): string[] {
    return (available || [])
        .map((name) => ({ name, distance: Math.abs(builtinFontSize(name) - size) }))
        .filter((entry) => builtinFontSize(entry.name) > 0)
        // Nearest first; on a tie prefer the LARGER size so text is never
        // under-sized (a 17 px device font previews at 18, not 16).
        .sort(
            (a, b) =>
                a.distance - b.distance ||
                builtinFontSize(b.name) - builtinFontSize(a.name)
        )
        .map((entry) => entry.name);
}
