/**
 * Shared `beforeLoadHook` normalization for the option-list widgets
 * (`Dropdown`, `Roller`).
 *
 * A panel screen stores `options` as an array; the EEZ model keeps it as a
 * newline-joined string (its `array:string` expression property), so the array
 * has to be flattened on load or every option is concatenated into one item.
 *
 * `selected` is deliberately NOT defaulted. When the panel leaves it out it
 * means "keep the widget's own default" (0 in LVGL). Filling in `0` made the
 * model carry a property the device never sent: the save wrote it, the re-export
 * could no longer match the imported screen, and an untouched
 * "Reset Device UI → re-import → deploy" reported 5 of 15 screens as changed.
 */
export function normalizeOptionsOnLoad(jsObject: { options?: any; optionsType?: any }) {
    const rawOptions = jsObject.options;
    if (Array.isArray(rawOptions)) {
        jsObject.options = rawOptions
            .map((option: any) =>
                typeof option === "string"
                    ? option
                    : option?.label || option?.text || option?.id || ""
            )
            .join("\n");
    }

    if (jsObject.optionsType == undefined) {
        jsObject.optionsType = "literal";
    }
}
