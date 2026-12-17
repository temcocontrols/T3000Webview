import { describe, it, expect } from "vitest";
import {
    checkDeviceCompatibility,
    DEVICE_FONTS,
    DEVICE_MAX_FILE_BYTES,
    findUndrawableChars,
    lvglVersionNewer,
} from "../../../src/lib/eez-studio/project-editor/build/device-compat";

const label = (extra: Record<string, any> = {}) => ({
    type: "Widget", sub_type: "label", x_pos: 0, y_pos: 0,
    width: 0, height: 0, obj_text: "hi", text_type: "literal", ...extra,
});

/** Base64 payload that starts with the PNG signature (8 bytes) and is `chars` long. */
const PNG_HEAD = "iVBORw0KGgo";
const pngBase64 = (chars: number) =>
    (PNG_HEAD + "A".repeat(Math.max(0, chars - PNG_HEAD.length))).slice(0, Math.max(12, chars));

const screen = (children: Record<string, any>, bitmaps: string[] = []) => ({
    bg_color: "#000000", bitmaps, fonts: [],
    widgets: { HomeScreen: { type: "Widget", sub_type: "screen", children } },
});

describe("checkDeviceCompatibility", () => {
    it("accepts a plain literal screen", () => {
        const r = checkDeviceCompatibility({ home_screen: screen({ L1: label() }) });
        expect(r.findings).toHaveLength(0);
        expect(r.ok).toBe(true);
    });

    it("accepts the widget types the renderer implements", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({
                P: { type: "Widget", sub_type: "panel", children: { L: label() } },
                B: { type: "Widget", sub_type: "button" },
                I: { type: "Widget", sub_type: "image" },
                IB: { type: "Widget", sub_type: "imagebutton", img_released: "backsmallarrow" },
                T: { type: "Widget", sub_type: "textarea" },
                S: { type: "Widget", sub_type: "switch" },
                C: { type: "Widget", sub_type: "checkbox" },
                D: { type: "Widget", sub_type: "dropdown" },
                R: { type: "Widget", sub_type: "roller" },
                A: { type: "Widget", sub_type: "arc" },
                CA: { type: "Widget", sub_type: "calendar" },
                K: { type: "Widget", sub_type: "keyboard" },
            }, ["backsmallarrow"]),
        });
        expect(r.findings).toEqual([]);
    });

    it("errors on a bar, a slider and a user widget", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({
                BAR: { type: "Widget", sub_type: "bar" },
                SLD: { type: "Widget", sub_type: "slider" },
                U: { type: "Widget", sub_type: "user_widget", widget: "X" },
            }),
        });
        expect(r.ok).toBe(false);
        expect(r.errors).toBe(3);
        expect(r.findings.map((f) => f.widget)).toEqual(["BAR", "SLD", "U"]);
    });

    it("errors on an unknown sub_type", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({ Q: { type: "Widget", sub_type: "spinner" } }),
        });
        expect(r.findings[0].code).toBe("unknown-widget");
        expect(r.ok).toBe(false);
    });

    it("blocks expression text — the device draws the raw source, not the value (TC-141)", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({ T: label({ text_type: "expression", obj_text: "project.neverWritten" }) }),
        });
        expect(r.ok).toBe(false);
        expect(r.errors).toBe(1);
        expect(r.findings[0].code).toBe("expression");
        expect(r.findings[0].widget).toBe("T");
        expect(r.findings[0].message).toContain("project.neverWritten");
    });

    it("warns on data-bound value and checked fields", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({
                A: { type: "Widget", sub_type: "arc", value_type: "expression" },
                C: { type: "Widget", sub_type: "checkbox", checked_type: "expression" },
            }),
        });
        expect(r.warnings).toBe(2);
        expect(r.ok).toBe(true);
    });

    it("warns on an image button with no image", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({ IB: { type: "Widget", sub_type: "imagebutton" } }),
        });
        expect(r.findings[0].code).toBe("image-button-empty");
        expect(r.ok).toBe(true);
    });

    it("errors on an action the device cannot execute", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({
                B: {
                    ...label(), sub_type: "button",
                    events: { CLICKED: { actions: [{ action: "setVariable" }] } },
                },
            }),
        });
        expect(r.ok).toBe(false);
        expect(r.findings[0].code).toBe("action");
    });

    it("accepts screen_change and flag_modify, warns on call", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({
                B: {
                    ...label(), sub_type: "button",
                    events: {
                        CLICKED: {
                            actions: [
                                { action: "screen_change", screen: "home_screen" },
                                { action: "flag_modify", target: "Panel2", flag: "hidden", mode: "add" },
                                { action: "call", function: "UpdateWifiConfig" },
                            ],
                        },
                    },
                },
            }),
        });
        expect(r.ok).toBe(true);
        expect(r.findings.map((f) => f.code)).toEqual(["action-call"]);
    });

    it("blocks a screen_change with no target screen", () => {
        // This is what a project saved with lost action parameters looks like:
        // every navigation silently becomes a button that does nothing.
        const r = checkDeviceCompatibility({
            home_screen: screen({
                B: {
                    ...label(), sub_type: "button",
                    events: { CLICKED: { actions: [{ action: "screen_change", screen: "" }] } },
                },
            }),
        });
        expect(r.ok).toBe(false);
        expect(r.findings.map((f) => f.code)).toEqual(["action-target"]);
        expect(r.findings[0].level).toBe("error");
    });

    it("blocks a screen_change to a screen that does not exist (TC-109)", () => {
        // Renaming a page leaves the old name in the action. The device commits
        // it with build_ok=true and the button silently does nothing.
        const r = checkDeviceCompatibility({
            main_menu: screen({
                B: {
                    ...label(), sub_type: "button",
                    events: { CLICKED: { actions: [{ action: "screen_change", screen: "time" }] } },
                },
            }),
        });
        expect(r.ok).toBe(false);
        expect(r.findings.map((f) => f.code)).toEqual(["action-target"]);
        expect(r.findings[0].level).toBe("error");
        expect(r.findings[0].message).toContain("time");
    });

    it("accepts a screen_change to a screen that exists", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({
                B: {
                    ...label(), sub_type: "button",
                    events: { CLICKED: { actions: [{ action: "screen_change", screen: "time2" }] } },
                },
            }),
            time2: screen({ L1: label() }),
        });
        expect(r.findings).toEqual([]);
        expect(r.ok).toBe(true);
    });

    it("warns on a flag_modify with no target", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({
                B: {
                    ...label(), sub_type: "button",
                    events: {
                        CLICKED: {
                            actions: [{ action: "flag_modify", flag: "hidden" }],
                        },
                    },
                },
            }),
        });
        expect(r.ok).toBe(true);
        expect(r.findings.map((f) => f.code)).toEqual(["action-target"]);
    });

    it("warns about images that are not declared in the screen bitmaps", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({ I: { type: "Widget", sub_type: "image", src: "snowflake_30" } }, []),
        });
        expect(r.findings.map((f) => f.code)).toEqual(["image-undeclared"]);
        expect(r.ok).toBe(true);
    });

    it("does not warn about declared images", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen(
                { I: { type: "Widget", sub_type: "image", src: "snowflake_30" } },
                ["snowflake_30"]
            ),
        });
        expect(r.findings).toEqual([]);
    });

    it("warns when a screen is larger than the comfortable request size", () => {
        const big = label({ obj_text: "x".repeat(420 * 1024) });
        const r = checkDeviceCompatibility({ home_screen: screen({ L: big }) });
        expect(r.findings.map((f) => f.code)).toEqual(["screen-too-large"]);
        expect(r.ok).toBe(true);
    });

    it("survives malformed input", () => {
        expect(checkDeviceCompatibility({} as any).ok).toBe(true);
        expect(checkDeviceCompatibility({ a: null, b: "x" } as any).ok).toBe(true);
        expect(
            checkDeviceCompatibility({ a: { widgets: { W: { sub_type: null } } } } as any).ok
        ).toBe(true);
    });
});

// ── Deployment closure: what the device will actually receive ──────────────
//
// `checkDeviceCompatibility(screens)` alone cannot tell whether a referenced
// image exists; the deploy passes the project's bitmaps and the images that will
// be staged (`extractDeviceImages`). A reference the deploy cannot satisfy used
// to ship and then paint nothing (a blank wallpaper on the panel).

const wallpaper = (name: string, children: Record<string, any> = {}, bitmaps: string[] = []) => ({
    ...screen(children, bitmaps),
    bg_image: name,
});

describe("checkDeviceCompatibility �?image closure", () => {
    it("ignores images entirely when no context is passed", () => {
        const r = checkDeviceCompatibility({ home_screen: wallpaper("shot") });
        expect(r.ok).toBe(true);
        expect(r.findings).toEqual([]);
    });

    it("errors when a wallpaper names a bitmap the project does not have", () => {
        const r = checkDeviceCompatibility(
            { home_screen: wallpaper("shot") },
            { bitmaps: [{ name: "background", image: "data:image/png;base64,AAAA" }], stagedImages: [] }
        );
        expect(r.ok).toBe(false);
        expect(r.findings.map((f) => f.code)).toEqual(["image-missing"]);
        expect(r.findings[0].message).toContain("shot");
        expect(r.findings[0].screen).toBe("home_screen");
    });

    it("errors when a declared bitmap has no image data to deploy", () => {
        const r = checkDeviceCompatibility(
            { home_screen: wallpaper("shot") },
            {
                bitmaps: [{ name: "shot", image: "" }],
                stagedImages: [{ name: "background", data_base64: pngBase64(12) }],
            }
        );
        expect(r.ok).toBe(false);
        expect(r.findings.map((f) => f.code)).toEqual(["image-missing"]);
        expect(r.findings[0].message).toContain("no image data");
    });

    it("errors for a widget image that will not be staged", () => {
        const r = checkDeviceCompatibility(
            { home_screen: screen({ I: { type: "Widget", sub_type: "image", src: "snowflake_30" } }, ["snowflake_30"]) },
            { bitmaps: [{ name: "snowflake_30", image: "" }], stagedImages: [] }
        );
        expect(r.ok).toBe(false);
        expect(r.findings.map((f) => f.code)).toEqual(["image-missing"]);
    });

    it("passes when every referenced image is declared and staged", () => {
        const r = checkDeviceCompatibility(
            {
                home_screen: wallpaper("shot", {
                    I: { type: "Widget", sub_type: "image", src: "snowflake_30" },
                }, ["snowflake_30"]),
            },
            {
                bitmaps: [{ name: "shot" }, { name: "snowflake_30" }],
                stagedImages: [
                    { name: "shot", data_base64: pngBase64(12) },
                    { name: "snowflake_30", data_base64: pngBase64(12) },
                ],
            }
        );
        expect(r.findings).toEqual([]);
        expect(r.ok).toBe(true);
    });

    it("assumes declared bitmaps are deployable when no staged list is given", () => {
        const r = checkDeviceCompatibility(
            { home_screen: wallpaper("shot") },
            { bitmaps: [{ name: "shot" }] }
        );
        expect(r.ok).toBe(true);
    });

    it("errors when an image body exceeds the device per-file limit", () => {
        // base64 of ~300 KB PNG bytes �?a ~400 KB staging body.
        const data = pngBase64(300 * 1024);
        const r = checkDeviceCompatibility(
            { home_screen: wallpaper("shot") },
            {
                bitmaps: [{ name: "shot" }],
                stagedImages: [{ name: "shot", data_base64: data }],
                maxFile: 256 * 1024,
            }
        );
        expect(r.ok).toBe(false);
        expect(r.findings.map((f) => f.code)).toEqual(["image-too-large"]);
        expect(r.findings[0].screen).toBe("(project)");
        // The message has to carry the numbers the user needs to act on.
        expect(r.findings[0].message).toContain("shot");
        expect(r.findings[0].message).toContain("256 KB");
    });

    it("accepts an image that fits the per-file limit", () => {
        const data = pngBase64(180 * 1024); // ~240 KB body
        const r = checkDeviceCompatibility(
            { home_screen: wallpaper("shot") },
            { bitmaps: [{ name: "shot" }], stagedImages: [{ name: "shot", data_base64: data }] }
        );
        expect(r.findings).toEqual([]);
        expect(r.ok).toBe(true);
    });

    it("uses the measured device limit when no maxFile is passed", () => {
        // One body of exactly the cap plus the JSON framing is over the line.
        const data = pngBase64(DEVICE_MAX_FILE_BYTES);
        const r = checkDeviceCompatibility(
            { home_screen: wallpaper("shot") },
            { bitmaps: [{ name: "shot" }], stagedImages: [{ name: "shot", data_base64: data }] }
        );
        expect(r.findings.map((f) => f.code)).toEqual(["image-too-large"]);
        expect(DEVICE_MAX_FILE_BYTES).toBe(256 * 1024);
    });
});

// ── Fonts: the studio's registry decides (TC-053 / TC-165) ─────────────────
//
// `device/info.fonts` is incomplete (it omits montserrat_12/14/20, which the
// panel does draw) and the renderer accepts any name (22 labels set to
// `lv_font_montserrat_99` still report `build_ok=true`), so the device cannot
// answer the question. The studio owns the list of faces the firmware compiles
// (DEVICE_FONTS) and warns on a widget that asks for anything else; the device's
// own list is unioned in so a firmware that reports more is not flagged.

const withFonts = (fonts: [string, number][]) => ({
    ...screen({ L1: label() }),
    fonts,
});

describe("checkDeviceCompatibility — fonts", () => {
    it("does not validate the screen-level fonts list", () => {
        const r = checkDeviceCompatibility({
            home_screen: withFonts([
                ["lv_font_montserrat_12", 12],
                ["lv_font_montserrat_20", 20],
                ["lv_font_montserrat_99", 99],
            ]),
        });
        expect(r.findings).toEqual([]);
        expect(r.ok).toBe(true);
    });

    it("warns on a widget font the firmware does not ship", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({ L1: label({ text_font: "lv_font_montserrat_99" }) }),
        });
        expect(r.findings.map((f) => f.code)).toEqual(["font-unknown"]);
        expect(r.findings[0].level).toBe("warning");
        expect(r.findings[0].widget).toBe("L1");
        expect(r.findings[0].message).toContain("lv_font_montserrat_99");
        expect(r.findings[0].message).toContain("lv_font_montserrat_18");
        expect(r.ok).toBe(true);
    });

    it("accepts every face of the registry", () => {
        for (const face of DEVICE_FONTS) {
            const r = checkDeviceCompatibility({
                home_screen: screen({ L1: label({ text_font: face }) }),
            });
            expect(r.findings).toEqual([]);
        }
    });

    it("accepts a face the device reported even when the registry lacks it", () => {
        const r = checkDeviceCompatibility(
            { home_screen: screen({ L1: label({ text_font: "lv_font_montserrat_48" }) }) },
            { fonts: ["lv_font_montserrat_48"] }
        );
        expect(r.findings).toEqual([]);
    });
});

// ── Glyph coverage (TC-086 / TC-143) ─────────────────────────────────
//
// The panel stores the text verbatim and draws anything outside the face's
// range as an empty box: `°C` draws, while `—`, `Ω`, `€`, CJK and emoji do not.

describe("checkDeviceCompatibility — glyphs", () => {
    it("accepts ASCII and the degree sign", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({ L1: label({ obj_text: "21.5 °C / OK" }) }),
        });
        expect(r.findings).toEqual([]);
        expect(r.ok).toBe(true);
    });

    it("warns on characters the montserrat faces cannot draw", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({
                Label28: label({ obj_text: "°C — Ω €", text_font: "lv_font_montserrat_18" }),
            }),
        });
        expect(r.findings.map((f) => f.code)).toEqual(["glyph-missing"]);
        expect(r.findings[0].level).toBe("warning");
        expect(r.findings[0].widget).toBe("Label28");
        expect(r.findings[0].message).toContain("—");
        expect(r.findings[0].message).toContain("Ω");
        expect(r.findings[0].message).toContain("€");
        expect(r.ok).toBe(true);
    });

    it("warns on CJK and emoji", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({ L1: label({ obj_text: "温度 °C 🌡" }) }),
        });
        expect(r.findings.map((f) => f.code)).toEqual(["glyph-missing"]);
    });

    it("checks placeholders and option lists too", () => {
        const r = checkDeviceCompatibility({
            home_screen: screen({
                T: { type: "Widget", sub_type: "textarea", placeholder: "—" },
                D: { type: "Widget", sub_type: "dropdown", options: ["A", "Ω"] },
            }),
        });
        expect(r.findings.map((f) => f.widget).sort()).toEqual(["D", "T"]);
        expect(r.findings.every((f) => f.code === "glyph-missing")).toBe(true);
    });

    it("collects the undrawable characters once across texts (shared helper)", () => {
        expect(findUndrawableChars(["21.5 °C", "Å", "°C — Ω €", "—"])).toEqual(["Å", "—", "Ω", "€"]);
        expect(findUndrawableChars(["", null, undefined, 42, "OK"])).toEqual([]);
    });
});

// ── LVGL target vs renderer (TC-062) ─────────────────────────────────

describe("lvglVersionNewer", () => {
    it("warns when the project targets an LVGL newer than the panel renders", () => {
        expect(lvglVersionNewer("9.5.0", "9.1.0")).toBe(true);
    });

    it("is quiet when the panel is the same or newer", () => {
        expect(lvglVersionNewer("9.1.0", "9.1.0")).toBe(false);
        expect(lvglVersionNewer("9.1.0", "9.5.0")).toBe(false);
    });

    it("treats an unknown version as nothing to compare", () => {
        expect(lvglVersionNewer("", "9.1.0")).toBe(false);
        expect(lvglVersionNewer("9.5.0", "")).toBe(false);
    });
});

// ── Payload shape (N13) ───────────────────────────────────────────────────
//
// The device stores whatever body it is given and only fails when the renderer
// decodes it, so a bitmap whose data is not base64 deploys "successfully" and
// draws nothing.

describe("checkDeviceCompatibility — payload shape", () => {
    const withPayload = (data_base64: string) =>
        checkDeviceCompatibility(
            { home_screen: wallpaper("shot") },
            { bitmaps: [{ name: "shot" }], stagedImages: [{ name: "shot", data_base64 }] }
        );

    it("errors on data that is not base64", () => {
        const r = withPayload("not base64 at all!!");
        expect(r.ok).toBe(false);
        expect(r.findings.map((f) => f.code)).toEqual(["image-corrupt"]);
        expect(r.findings[0].message).toContain("shot");
    });

    it("errors on a payload whose length cannot be base64", () => {
        const r = withPayload("AAAAA");
        expect(r.findings.map((f) => f.code)).toEqual(["image-corrupt"]);
        expect(r.findings[0].message).toContain("multiple of 4");
    });

    it("accepts a padded payload", () => {
        expect(withPayload("iVBORw0KGgo=").findings).toEqual([]);
    });

    it("rejects base64 that is no image at all — a text file renamed .png (TC-043)", () => {
        const text = Buffer.from("this is a text file, renamed to .png\n").toString("base64");
        const r = withPayload(text);
        expect(r.findings.map((f) => f.code)).toEqual(["image-not-image"]);
        expect(r.findings[0].message).toContain("not an image");
        expect(r.ok).toBe(false);
    });

    it("accepts PNG, JPEG, GIF and BMP payloads", () => {
        for (const hex of ["89504e470d0a1a0a", "ffd8ffe0", "474946383961", "424d"]) {
            const payload = Buffer.concat([Buffer.from(hex, "hex"), Buffer.alloc(64)]).toString("base64");
            expect(withPayload(payload).findings, hex).toEqual([]);
        }
    });
});
