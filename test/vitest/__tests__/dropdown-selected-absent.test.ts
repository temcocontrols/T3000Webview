/**
 * A dropdown/roller the panel did not configure must stay unconfigured.
 *
 * Reported from the field: after "Reset Device UI" → re-import, an untouched
 * deploy reported 5 of 15 screens as changed, and the only difference in each
 * was `selected: 0` appearing on widgets that had no `selected` in the panel's
 * JSON. The load hook used to fill it in; LVGL's own default is 0 anyway, but
 * the model then carried a property the device never sent — the save wrote it,
 * and the re-export could no longer match the imported screen.
 */
import { describe, expect, it } from "vitest";

import { normalizeOptionsOnLoad } from "../../../src/lib/t3-eez-studio/project-editor/lvgl/widgets/normalize-options";

describe("widget option-list load normalization", () => {
    it("does not invent `selected` when the panel did not set it", () => {
        const jsObject: any = { options: ["1 Hour", "2 Hours", "3 Hours"] };
        normalizeOptionsOnLoad(jsObject);
        expect("selected" in jsObject).toBe(false);
        expect("selectedType" in jsObject).toBe(false);
    });

    it("keeps a selection the panel did set", () => {
        const jsObject: any = { options: ["1 Hour", "2 Hours"], selected: 2, selectedType: "literal" };
        normalizeOptionsOnLoad(jsObject);
        expect(jsObject.selected).toBe(2);
        expect(jsObject.selectedType).toBe("literal");
    });

    it("flattens an array of options into a newline-joined string", () => {
        const jsObject: any = { options: [{ label: "A" }, "B"] };
        normalizeOptionsOnLoad(jsObject);
        expect(jsObject.options).toBe("A\nB");
        expect(jsObject.optionsType).toBe("literal");
    });

    it("leaves an already-normalized options string alone", () => {
        const jsObject: any = { options: "A\nB", optionsType: "expression" };
        normalizeOptionsOnLoad(jsObject);
        expect(jsObject.options).toBe("A\nB");
        expect(jsObject.optionsType).toBe("expression");
    });
});
