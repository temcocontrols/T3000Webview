import path from "path";

import type { IEezObject } from "project-editor/core/object";
import { ProjectEditor } from "project-editor/project-editor-interface";
import type { Bitmap, BitmapData } from "project-editor/features/bitmap/bitmap";
import type { IWasmFlowRuntime } from "eez-studio-types";
import LogUtil from "@hvac/Util/LogUtil";

// ── LVGL Image Converter (lv_img_conv_v9) ──────────────────────────────
// Electron:  const { LVGLImage } = require("./lv_img_conv_v9/index.js")
// Browser:   Vite cannot pre-bundle this CJS module because it requires
//            Node builtins (fs/os/path/cp) that can't be converted to ESM.
//            We bypass Vite by fetching the raw file and executing it with
//            a polyfilled require() that provides browser-compatible stubs.
// ────────────────────────────────────────────────────────────────────────

let _cachedLVGLImage: any = null;

/**
 * Load the pngjs UMD bundle (`window.png`) into the page.
 *
 * It has to be a plain `<script>` — the file is Browserify UMD, so it cannot be imported as a module
 * (`?url` gives us its URL instead). Two practical failure modes are handled here, because the build
 * otherwise dies with only `Failed to load pngjs/browser.js: [object Event]`, which says nothing:
 *
 *  1. **A cached failure.** WebView2 (what T3000 hosts this in) will happily keep serving a cached
 *     404 for an asset URL after the file has been published, so a retry gets a cache-busted URL.
 *  2. **A blocked `<script>`.** If the element still errors, try fetching the text and evaluating it
 *     directly; the UMD assigns `window.png` either way.
 *
 * The URL is part of every message so the next failure names the file to look for.
 */
function loadPngjsUmd(moduleUrl: string): Promise<any> {
    const resolved = new URL(moduleUrl, document.baseURI).href;

    const viaScriptTag = (src: string) =>
        new Promise<any>((resolve, reject) => {
            const script = document.createElement("script");
            script.src = src;
            script.onload = () => {
                const mod = (window as any).png;
                if (mod && typeof mod.PNG === "function") {
                    resolve(mod);
                } else {
                    reject(new Error(`loaded, but it did not define window.png.PNG (${src})`));
                }
            };
            script.onerror = () => reject(new Error(`the script element failed to load ${src}`));
            document.head.appendChild(script);
        });

    const viaFetchAndEval = async (src: string) => {
        const response = await fetch(src, { cache: "reload" });
        if (!response.ok) {
            throw new Error(`fetch ${src} → HTTP ${response.status}`);
        }
        const source = await response.text();
        // Classic UMD, not a module: `module`/`exports` must be undefined so it takes the
        // "attach to the global object" branch.
        new Function(source)();
        const mod = (window as any).png;
        if (mod && typeof mod.PNG === "function") {
            return mod;
        }
        throw new Error(`evaluated, but it did not define window.png.PNG (${src})`);
    };

    const bust = (src: string) => src + (src.includes("?") ? "&" : "?") + "v=" + Date.now();

    return viaScriptTag(resolved)
        .catch((first: Error) => viaScriptTag(bust(resolved)).catch(() => viaFetchAndEval(bust(resolved))))
        .catch((last: Error) => {
            throw new Error(`Failed to load pngjs/browser.js: ${last.message}`);
        });
}

async function getLVGLImageClass(): Promise<any> {
    if (_cachedLVGLImage) return _cachedLVGLImage;

    // Electron / Node.js: native require() works
    if (typeof require !== "undefined" && typeof window === "undefined") {
        const m = require("./lv_img_conv_v9/index.js");
        _cachedLVGLImage = m.LVGLImage;
        return _cachedLVGLImage;
    }

    // Browser: bypass Vite — fetch raw JS, execute with polyfilled require()
    const url = new URL("./lv_img_conv_v9/index.js", import.meta.url).href;
    const resp = await fetch(url);
    if (!resp.ok) throw new Error("Failed to fetch lv_img_conv_v9: " + resp.status);
    const src = await resp.text();

    // Load lz4js (pure JS — safe via Vite import) and pngjs via script tag
    // to completely bypass Vite pre-bundling (which fails on util.inherits).
    const [lz4jsModule] = await Promise.all([
        import("lz4js")
    ]);

    // Ensure the full Buffer polyfill is globally available before loading
    // pngjs, so its internal sliced buffers get readUInt32BE etc.
    var _savedGlobalBuffer = (window as any).Buffer;
    (window as any).Buffer = (await import("buffer")).Buffer;

    // Load pngjs/browser.js UMD via script tag — it sets window.png.
    // Use Vite's ?url import for the resolved static file URL (no bundling).
    var _pngjs: any = (window as any).png;  // may already be cached
    if (!_pngjs || typeof _pngjs.PNG !== "function") {
        const pngjsUrl = (await import("pngjs/browser.js?url") as any).default;
        _pngjs = await loadPngjsUmd(pngjsUrl);
    }
    LogUtil.Debug("[DIAG-LVGL-PNGJS] loaded via script, PNG:", typeof _pngjs?.PNG);

    // Polyfill Node.js builtins for the browser.
    var EE = (await import("events")).EventEmitter;

    var _utilInherits = function(ctor: any, superCtor: any) {
        if (typeof superCtor !== "function") {
            throw new TypeError("The super constructor to `inherits` must be a function, got " + String(superCtor));
        }
        ctor.super_ = superCtor;
        Object.setPrototypeOf(ctor.prototype, superCtor.prototype);
    };

    // Minimal stream polyfill for lv_img_conv_v9 (it references stream only
    // for pngjs calls; pngjs/browser.js handles its own stream internally).
    function _DummyStream(this: any) { EE.call(this); }
    _DummyStream.prototype = Object.create(EE.prototype);
    _DummyStream.prototype.constructor = _DummyStream;

    const polyfills: Record<string, any> = {
        fs: {
            readFileSync: function() { throw new Error("fs.readFileSync not available in browser"); },
            existsSync: function() { return false; },
            mkdirSync: function() {},
        },
        path: {
            basename: function(p: string) { var parts = p.replace(/\\/g, "/").split("/"); return parts[parts.length - 1]; },
            dirname: function(p: string) { var parts = p.replace(/\\/g, "/").split("/"); parts.pop(); return parts.join("/") || "."; },
            extname: function(p: string) { var m = p.match(/\.[^.]+$/); return m ? m[0] : ""; },
            join: function() { return Array.prototype.join.call(arguments, "/"); },
        },
        os: { tmpdir: function() { return "/tmp"; }, homedir: function() { return "/"; } },
        child_process: { spawnSync: function() { throw new Error("child_process not available"); } },
        events: { EventEmitter: EE },
        stream: { Transform: _DummyStream, Readable: _DummyStream, Writable: _DummyStream, Duplex: _DummyStream, PassThrough: _DummyStream, Stream: _DummyStream },
        util: { inherits: _utilInherits },
        pngjs: _pngjs,
        lz4js: (lz4jsModule as any).default || lz4jsModule,
        quantize: null,
    };

    // Execute the raw source in a sandboxed scope
    var moduleObj: any = { exports: {} };
    var _requireLog: string[] = [];
    var fakeRequire = function(name: string) {
        _requireLog.push("require(" + name + ")");
        if (polyfills.hasOwnProperty(name)) return polyfills[name];
        throw new Error("lv_img_conv_v9 require(\"" + name + "\") not polyfilled");
    };
    try {
        var fn = new Function("module", "exports", "require", "__filename", "__dirname", src);
        fn(moduleObj, moduleObj.exports, fakeRequire, url, url.replace(/\/[^/]+$/, ""));
        LogUtil.Debug("[DIAG-LVGL-SANDBOX] require log:", _requireLog.join(" → "));
    } catch (e: any) {
        console.error("[DIAG-LVGL-SANDBOX] init error:", e.message || e);
        console.error("[DIAG-LVGL-SANDBOX] require log before crash:", _requireLog.join(" → "));
        throw e;
    }

    _cachedLVGLImage = moduleObj.exports.LVGLImage;
    if (!_cachedLVGLImage) throw new Error("LVGLImage not found in lv_img_conv_v9 module");
    return _cachedLVGLImage;
}
import {
    CF_ALPHA_1_BIT,
    CF_ALPHA_2_BIT,
    CF_ALPHA_4_BIT,
    CF_ALPHA_8_BIT,
    CF_INDEXED_1_BIT,
    CF_INDEXED_2_BIT,
    CF_INDEXED_4_BIT,
    CF_INDEXED_8_BIT,
    CF_L8,
    CF_RAW,
    CF_RAW_ALPHA,
    CF_RAW_CHROMA,
    CF_RGB565,
    CF_RGB565A8,
    CF_TRUE_COLOR,
    CF_TRUE_COLOR_ALPHA,
    CF_TRUE_COLOR_CHROMA,
    LVGLStylePropCode,
    LVGL_EVENTS_V8,
    LVGL_EVENTS_V9_2_2,
    LVGL_EVENTS_V9_3_0,
    LVGL_EVENTS_V9_5_0,
    LVGL_FLAG_CODES,
    LVGL_FLAG_CODES_90,
    LVGL_PARTS_8,
    LVGL_PARTS_9
} from "project-editor/lvgl/lvgl-constants";
import type { LVGLVersion } from "project-editor/project/project";

////////////////////////////////////////////////////////////////////////////////

const V8_LV_COORD_TYPE_SHIFT = 13;
const V8_LV_COORD_TYPE_SPEC = 1 << V8_LV_COORD_TYPE_SHIFT;
function V8_LV_COORD_SET_SPEC(x: number) {
    return x | V8_LV_COORD_TYPE_SPEC;
}

const V8_LV_COORD_MAX = (1 << V8_LV_COORD_TYPE_SHIFT) - 1;

function V8_LV_PCT(x: number) {
    return x < 0 ? V8_LV_COORD_SET_SPEC(1000 - x) : V8_LV_COORD_SET_SPEC(x);
}

const V8_LV_SIZE_CONTENT = V8_LV_COORD_SET_SPEC(2001);

////////////////////////////////////////////////////////////////////////////////

const V9_LV_COORD_TYPE_SHIFT = 29;
const V9_LV_COORD_TYPE_SPEC = 1 << V9_LV_COORD_TYPE_SHIFT;

function V9_LV_COORD_SET_SPEC(x: number) {
    return x | V9_LV_COORD_TYPE_SPEC;
}

const V9_LV_COORD_MAX = (1 << V9_LV_COORD_TYPE_SHIFT) - 1;

const V9_LV_PCT_STORED_MAX = V9_LV_COORD_MAX - 1;

const V9_LV_PCT_POS_MAX = V9_LV_PCT_STORED_MAX / 2;

function V9_LV_PCT(x: number) {
    return V9_LV_COORD_SET_SPEC(
        x < 0
            ? V9_LV_PCT_POS_MAX - Math.max(x, -V9_LV_PCT_POS_MAX)
            : Math.min(x, V9_LV_PCT_POS_MAX)
    );
}

const V9_LV_SIZE_CONTENT = V9_LV_COORD_SET_SPEC(V9_LV_COORD_MAX);

////////////////////////////////////////////////////////////////////////////////

const version_8 = {
    wasmFlowRuntime: "/eez-studio-wasm/wasm/lvgl/8.4.0/lvgl_runtime_v8.4.0.js",

    LV_COORD: {
        LV_COORD_MAX: V8_LV_COORD_MAX,
        LV_SIZE_CONTENT: V8_LV_SIZE_CONTENT,
        LV_PCT: V8_LV_PCT
    },

    bitmapColorFormats: [
        { id: CF_ALPHA_1_BIT, label: "ALPHA 1 BIT" },
        { id: CF_ALPHA_2_BIT, label: "ALPHA 2 BIT" },
        { id: CF_ALPHA_4_BIT, label: "ALPHA 4 BIT" },
        { id: CF_ALPHA_8_BIT, label: "ALPHA 8 BIT" },

        { id: CF_INDEXED_1_BIT, label: "INDEXED 1 BIT" },
        { id: CF_INDEXED_2_BIT, label: "INDEXED 2 BIT" },
        { id: CF_INDEXED_4_BIT, label: "INDEXED 4 BIT" },
        { id: CF_INDEXED_8_BIT, label: "INDEXED 8 BIT" },

        { id: CF_RAW, label: "RAW" },
        { id: CF_RAW_CHROMA, label: "RAW CHROMA" },
        { id: CF_RAW_ALPHA, label: "RAW ALPHA" },

        { id: CF_TRUE_COLOR, label: "TRUE COLOR" },
        {
            id: CF_TRUE_COLOR_ALPHA,
            label: "TRUE COLOR ALPHA"
        },
        {
            id: CF_TRUE_COLOR_CHROMA,
            label: "TRUE COLOR CHROMA"
        },

        { id: CF_RGB565A8, label: "RGB565A8" }
    ],

    lvglBitmapToSourceFile: async (
        bitmap: Bitmap,
        fileName: string,
        binFile?: boolean
    ) => {
        const { convertImage } = await import("./lv_img_conv/lib/convert");
        const { ImageMode, OutputMode } = await import(
            "./lv_img_conv/lib/enums"
        );

        const TO_IMAGE_MODE = {
            [CF_ALPHA_1_BIT.toString()]: ImageMode.CF_ALPHA_1_BIT,
            [CF_ALPHA_2_BIT.toString()]: ImageMode.CF_ALPHA_2_BIT,
            [CF_ALPHA_4_BIT.toString()]: ImageMode.CF_ALPHA_4_BIT,
            [CF_ALPHA_8_BIT.toString()]: ImageMode.CF_ALPHA_8_BIT,

            [CF_INDEXED_1_BIT.toString()]: ImageMode.CF_INDEXED_1_BIT,
            [CF_INDEXED_2_BIT.toString()]: ImageMode.CF_INDEXED_2_BIT,
            [CF_INDEXED_4_BIT.toString()]: ImageMode.CF_INDEXED_4_BIT,
            [CF_INDEXED_8_BIT.toString()]: ImageMode.CF_INDEXED_8_BIT,

            [CF_RAW.toString()]: ImageMode.CF_RAW,
            [CF_RAW_CHROMA.toString()]: ImageMode.CF_RAW_CHROMA,
            [CF_RAW_ALPHA.toString()]: ImageMode.CF_RAW_ALPHA,

            [CF_TRUE_COLOR.toString()]: ImageMode.CF_TRUE_COLOR,
            [CF_TRUE_COLOR_ALPHA.toString()]: ImageMode.CF_TRUE_COLOR_ALPHA,
            [CF_TRUE_COLOR_CHROMA.toString()]:
                ImageMode.CF_TRUE_COLOR_CHROMA,

            [CF_RGB565A8.toString()]: ImageMode.CF_RGB565A8
        };

        function loadImage(url: string) {
            return new Promise<HTMLImageElement | null>(resolve => {
                const image = new Image();
                image.onload = () => resolve(image);
                image.onerror = () => resolve(null);
                image.src = url;
            });
        }

        const image = await loadImage(bitmap.imageSrc);
        if (!image) {
            return "";
        }

        const embeddedImage = await bitmap.getEmbeddedImage();

        const cf = TO_IMAGE_MODE[bitmap.bpp.toString()];

        if (cf == ImageMode.CF_RAW_CHROMA || cf == ImageMode.CF_RAW_ALPHA) {
            // for example: data:image/png;base64,
            const data: Uint8Array = Buffer.from(
                embeddedImage.substring(embeddedImage.indexOf(",") + 1),
                "base64"
            );
            return (await convertImage(data, {
                cf,
                outName: fileName,
                swapEndian: false,
                outputFormat: binFile ? OutputMode.BIN : OutputMode.C,
                binaryFormat: bitmap.lvglBinaryOutputFormat,
                overrideWidth: image.width,
                overrideHeight: image.height,
                dith: bitmap.lvglDither
            })) as string | ArrayBuffer;
        } else {
            return (await convertImage(image, {
                cf,
                outName: fileName,
                swapEndian: false,
                outputFormat: binFile ? OutputMode.BIN : OutputMode.C,
                binaryFormat: bitmap.lvglBinaryOutputFormat,
                overrideWidth: image.width,
                overrideHeight: image.height,
                dith: bitmap.lvglDither
            })) as string | ArrayBuffer;
        }
    },

    getLvglStylePropName: (stylePropName: string) => stylePropName,

    getLvglBitmapPtr: (wasm: IWasmFlowRuntime, bitmapData: BitmapData) => {
        let bitmapPtr = wasm._malloc(4 + 4 + 4 + bitmapData.pixels.length);

        if (!bitmapPtr) {
            return 0;
        }

        const LV_IMG_CF_TRUE_COLOR = 4;
        const LV_IMG_CF_TRUE_COLOR_ALPHA = 5;
        const LV_IMG_CF_RGB565A8 = 20;

        let header =
            ((bitmapData.bpp == 32
                ? LV_IMG_CF_TRUE_COLOR_ALPHA
                : bitmapData.bpp == 24
                ? LV_IMG_CF_TRUE_COLOR
                : LV_IMG_CF_RGB565A8) <<
                0) |
            (bitmapData.width << 10) |
            (bitmapData.height << 21);

        wasm.HEAP32[(bitmapPtr >> 2) + 0] = header;

        wasm.HEAP32[(bitmapPtr >> 2) + 1] = bitmapData.pixels.length;

        const offset = bitmapPtr + 12;

        wasm.HEAP32[(bitmapPtr >> 2) + 2] = offset;

        for (let i = 0; i < bitmapData.pixels.length; i++) {
            wasm.HEAP8[offset + i] = bitmapData.pixels[i];
        }

        return bitmapPtr;
    },

    getLvglFlagCodes: () => {
        return LVGL_FLAG_CODES;
    },

    defaultFontBpp: 8,

    LVGL_EVENTS: LVGL_EVENTS_V8,

    LVGL_PARTS: LVGL_PARTS_8
};

const version_9 = {
    wasmFlowRuntime: "project-editor/flow/runtime/wasm/lvgl_runtime_v9.2.2.js",

    LV_COORD: {
        LV_COORD_MAX: V9_LV_COORD_MAX,
        LV_SIZE_CONTENT: V9_LV_SIZE_CONTENT,
        LV_PCT: V9_LV_PCT
    },

    bitmapColorFormats: [
        { id: CF_L8, label: "L8" },

        { id: CF_INDEXED_1_BIT, label: "I1" },
        { id: CF_INDEXED_2_BIT, label: "I2" },
        { id: CF_INDEXED_4_BIT, label: "I4" },
        { id: CF_INDEXED_8_BIT, label: "I8" },

        { id: CF_ALPHA_1_BIT, label: "A1" },
        { id: CF_ALPHA_2_BIT, label: "A2" },
        { id: CF_ALPHA_4_BIT, label: "A4" },
        { id: CF_ALPHA_8_BIT, label: "A8" },

        { id: CF_TRUE_COLOR_ALPHA, label: "ARGB8888" },
        { id: CF_TRUE_COLOR_CHROMA, label: "XRGB8888" },
        { id: CF_RGB565, label: "RGB565" },
        { id: CF_RGB565A8, label: "RGB565A8" },
        { id: CF_TRUE_COLOR, label: "RGB888" },

        { id: CF_RAW, label: "RAW" },
        { id: CF_RAW_ALPHA, label: "RAW ALPHA" }
    ],

    lvglBitmapToSourceFile: async (
        bitmap: Bitmap,
        fileName: string,
        binFile?: boolean
    ) => {
        const TO_IMAGE_MODE = {
            [CF_L8.toString()]: "L8",

            [CF_INDEXED_1_BIT.toString()]: "I1",
            [CF_INDEXED_2_BIT.toString()]: "I2",
            [CF_INDEXED_4_BIT.toString()]: "I4",
            [CF_INDEXED_8_BIT.toString()]: "I8",

            [CF_ALPHA_1_BIT.toString()]: "A1",
            [CF_ALPHA_2_BIT.toString()]: "A2",
            [CF_ALPHA_4_BIT.toString()]: "A4",
            [CF_ALPHA_8_BIT.toString()]: "A8",

            [CF_TRUE_COLOR_ALPHA.toString()]: "ARGB8888",
            [CF_TRUE_COLOR_CHROMA.toString()]: "XRGB8888",
            [CF_RGB565.toString()]: "RGB565",
            [CF_RGB565A8.toString()]: "RGB565A8",
            [CF_TRUE_COLOR.toString()]: "RGB888",

            [CF_RAW.toString()]: "RAW",
            [CF_RAW_ALPHA.toString()]: "RAW_ALPHA"
        };

        // Load LVGLImage synchronously (Electron) or via await import (browser/Vite).
        // Same path as Electron: const { LVGLImage } = require("./lv_img_conv_v9/index.js")
        const LVGLImage = await getLVGLImageClass();
        LogUtil.Debug("[DIAG-LVGL-BUILD] LVGLImage loaded, type=", typeof LVGLImage, "name=", LVGLImage?.name);

        // getEmbeddedImage returns a data-URI string in the browser (e.g.
        // "data:image/png;base64,iVBOR..."). Convert to Buffer for lv_img_conv_v9.
        let embedded: any = await bitmap.getEmbeddedImage();
        LogUtil.Debug("[DIAG-LVGL-BUILD] embeddedImage raw: type=", typeof embedded, "len=", embedded?.length);
        if (typeof embedded === "string" && embedded.startsWith("data:")) {
            const b64 = embedded.includes(",") ? embedded.split(",")[1] : embedded;
            embedded = Buffer.from(b64, "base64");
            LogUtil.Debug("[DIAG-LVGL-BUILD] converted data URI to Buffer, len=", embedded.length);
        }

        try {
            const img = await new LVGLImage().from_png(embedded, TO_IMAGE_MODE[bitmap.bpp.toString()], 0x000000, false, false, false, false);

            let result;
            if (binFile) {
                result = img.to_bin_as_buffer('NONE');
            } else {
                const baseName = path.basename(fileName, path.extname(fileName));
                result = img.to_c_array_as_string(baseName + '.c');
            }
            return result;
        } catch (err) {
            console.error(err);
            throw err;
        }
    },

    getLvglStylePropName: (stylePropName: string) => {
        if (stylePropName == "bg_img_src") {
            return "bg_image_src";
        } else if (stylePropName == "bg_img_opa") {
            return "bg_image_opa";
        } else if (stylePropName == "bg_img_recolor") {
            return "bg_image_recolor";
        } else if (stylePropName == "bg_img_recolor_opa") {
            return "bg_image_recolor_opa";
        } else if (stylePropName == "bg_img_tiled") {
            return "bg_image_tiled";
        } else if (stylePropName == "img_opa") {
            return "image_opa";
        } else if (stylePropName == "img_recolor") {
            return "image_recolor";
        } else if (stylePropName == "img_recolor_opa") {
            return "image_recolor_opa";
        } else if (stylePropName == "arc_img_src") {
            return "arc_image_src";
        }
        return stylePropName;
    },

    getLvglBitmapPtr: (wasm: IWasmFlowRuntime, bitmapData: BitmapData) => {
        let bitmapPtr = wasm._malloc(
            4 + 4 + 4 + 4 + 4 + bitmapData.pixels.length
        );

        if (!bitmapPtr) {
            return 0;
        }

        const LV_IMAGE_HEADER_MAGIC = 0x19;
        const LV_COLOR_FORMAT_ARGB8888 = 0x10;

        const FLAGS = 0;

        // lv_image_header_t
        {
            // uint32_t magic: 8;          /*Magic number. Must be LV_IMAGE_HEADER_MAGIC*/
            // uint32_t cf : 8;            /*Color format: See `lv_color_format_t`*/
            // uint32_t flags: 16;         /*Image flags, see `lv_image_flags_t`*/
            wasm.HEAP32[(bitmapPtr >> 2) + 0] =
                LV_IMAGE_HEADER_MAGIC |
                (LV_COLOR_FORMAT_ARGB8888 << 8) |
                (FLAGS << 16);

            // uint32_t w: 16;
            // uint32_t h: 16;
            wasm.HEAP32[(bitmapPtr >> 2) + 1] =
                bitmapData.width | (bitmapData.height << 16);

            // uint32_t stride: 16;        /*Number of bytes in a row*/
            // uint32_t reserved_2: 16;    /*Reserved to be used later*/
            wasm.HEAP32[(bitmapPtr >> 2) + 2] = 4 * bitmapData.width;
        }

        // uint32_t data_size;     /**< Size of the image in bytes*/
        wasm.HEAP32[(bitmapPtr >> 2) + 3] = bitmapData.pixels.length;

        // const uint8_t * data;   /**< Pointer to the data of the image*/
        const offset = bitmapPtr + 20;
        wasm.HEAP32[(bitmapPtr >> 2) + 4] = offset;

        for (let i = 0; i < bitmapData.pixels.length; i++) {
            wasm.HEAP8[offset + i] = bitmapData.pixels[i];
        }

        return bitmapPtr;
    },

    getLvglFlagCodes: () => {
        return LVGL_FLAG_CODES_90;
    },

    defaultFontBpp: 4,

    LVGL_EVENTS: LVGL_EVENTS_V9_2_2,

    LVGL_PARTS: LVGL_PARTS_9
};

const versions = {
    "8.4.0": version_8,
    "9.2.2": version_9,
    "9.3.0": {
        ...version_9, 
        wasmFlowRuntime: "project-editor/flow/runtime/wasm/lvgl_runtime_v9.3.0.js",
        LVGL_EVENTS: LVGL_EVENTS_V9_3_0,
        defaultFontBpp: 8
    },
    "9.4.0": {
        ...version_9, 
        wasmFlowRuntime: "project-editor/flow/runtime/wasm/lvgl_runtime_v9.4.0.js",
        LVGL_EVENTS: LVGL_EVENTS_V9_3_0,
        defaultFontBpp: 8
    },
    "9.5.0": {
        ...version_9, 
        wasmFlowRuntime: "project-editor/flow/runtime/wasm/lvgl_runtime_v9.5.0.js",
        LVGL_EVENTS: LVGL_EVENTS_V9_5_0,
        defaultFontBpp: 8
    },
};

type Version = (typeof versions)["8.4.0"];

function getVersionPropertyForLvglVersion<
    PN extends keyof (typeof versions)["8.4.0"]
>(lvglVersion: LVGLVersion, propertyName: PN): Version[PN] {
    const version = versions[lvglVersion];
    return version[propertyName];
}

function getVersionProperty<PN extends keyof (typeof versions)["8.4.0"]>(
    object: IEezObject,
    propertyName: PN
): Version[PN] {
    return getVersionPropertyForLvglVersion(
        ProjectEditor.getProject(object).settings.general.lvglVersion,
        propertyName
    );
}

////////////////////////////////////////////////////////////////////////////////

const wasmFlowRuntimeConstructors: {
    [key: string]: any;
} = {};

// Serializes Emscripten glue <script> loads so only one glue script evaluates at
// a time. Every version's glue writes the SAME shared globalThis.LVGLWasmRuntime;
// if two versions evaluated concurrently the last one to run would win and a
// version could capture another version's factory → wrong glue + wrong wasm →
// "missing Wasm export" (e.g. 9.5.0 glue + 8.4.0 wasm).
//
// The chain lives on globalThis so it is SHARED even if this module is bundled
// more than once — two independent chains would let two versions' glues evaluate
// concurrently again.
const GLUE_LOAD_CHAIN_KEY = "__LVGL_GLUE_LOAD_CHAIN";
function getGlueLoadChain(): Promise<void> {
    let chain = (globalThis as any)[GLUE_LOAD_CHAIN_KEY] as Promise<void> | undefined;
    if (!chain) {
        chain = Promise.resolve();
        (globalThis as any)[GLUE_LOAD_CHAIN_KEY] = chain;
    }
    return chain;
}
function setGlueLoadChain(chain: Promise<void>): void {
    (globalThis as any)[GLUE_LOAD_CHAIN_KEY] = chain;
}

export function getLvglWasmFlowRuntimeConstructor(
    lvglVersion: LVGLVersion
): any {
    const wasmFlowRuntime = getVersionPropertyForLvglVersion(
        lvglVersion,
        "wasmFlowRuntime"
    );

    let wasmFlowRuntimeConstructor =
        wasmFlowRuntimeConstructors[wasmFlowRuntime];
    if (!wasmFlowRuntimeConstructor) {
        try {
            wasmFlowRuntimeConstructor = require(wasmFlowRuntime);
        } catch {
            // ignore
        }
        wasmFlowRuntimeConstructors[wasmFlowRuntime] =
            wasmFlowRuntimeConstructor;
    }

    // In browser, require() returns {} — load the Emscripten JS glue via
    // a script tag for proper Module with emscripten_set_main_loop & locateFile
    if (typeof wasmFlowRuntimeConstructor !== "function" && typeof window !== "undefined") {
        const fileName = wasmFlowRuntime.replace(/^.*[/\\]/, "");
        const versionMatch = fileName.match(/v?(\d+\.\d+\.\d+)/);
        const version = versionMatch ? versionMatch[1] : "9.5.0";
        const jsUrl = `/eez-studio-wasm/wasm/lvgl/${version}/${fileName}`;
        // Per-version glue slot. The emscripten glue assigns the SHARED
        // globalThis.LVGLWasmRuntime, so we capture it into a version-specific
        // slot right after THIS version's script alone has evaluated.
        const globalKey = `LVGLWasmRuntime_${version.replace(/\./g, "_")}`;

        // Load the JS glue for this version — serialized through wasmGlueLoadChain
        // so only one glue script evaluates at a time (race-free capture). Retries
        // transient failures and never rejects the chain, so one bad load can't
        // block the other versions.
        const loadPromise = (() => {
            if ((globalThis as any)[globalKey]) return Promise.resolve();
            const myLoad = getGlueLoadChain().then(async () => {
                if ((globalThis as any)[globalKey]) return;
                for (let attempt = 1; attempt <= 4; attempt++) {
                    try {
                        // CRITICAL: load the glue as an ES MODULE (fetch text →
                        // Blob → dynamic import), NOT as a classic <script>.
                        //
                        // The Emscripten glue declares its helper functions
                        // (runWasmModule / createWasm / assignWasmExports /
                        // receiveInstance / findWasmBinary / wasmBinaryFile / …)
                        // at TOP LEVEL. As a classic <script> they become
                        // GLOBALS, so when two versions' glue scripts evaluate in
                        // the same page the LAST one to evaluate overwrites them
                        // ALL. Then a factory from one version internally calls
                        // ANOTHER version's helpers → e.g. the 9.5.0 factory calls
                        // the 8.4.0 assignWasmExports which checks the 9.5.0 wasm
                        // (via __lvglWasmUrl) for `lv_disp_flush_ready` → abort
                        // "missing Wasm export: lv_disp_flush_ready". This is the
                        // exact "mounts 9.5.0 but the error is in 8.4.0.js" bug.
                        //
                        // Evaluating as a module scopes every declaration to that
                        // module, so each version's factory always uses ITS OWN
                        // helpers. fetch({cache:"no-store"}) also guarantees the
                        // fresh backend glue (never a stale SW/HTTP cached copy).
                        const res = await fetch(jsUrl, { cache: "no-store" });
                        if (!res.ok) {
                            throw new Error("HTTP " + res.status + " for " + jsUrl);
                        }
                        const text = await res.text();
                        const blobUrl = URL.createObjectURL(
                            new Blob([text], { type: "text/javascript" })
                        );
                        try {
                            await import(/* @vite-ignore */ blobUrl);
                        } finally {
                            URL.revokeObjectURL(blobUrl);
                        }
                        // The glue's last statement sets globalThis.LVGLWasmRuntime;
                        // module evaluation completes before import() resolves, so
                        // this is THIS version's factory. Capture it immediately
                        // (the serialized chain guarantees no other glue evaluated
                        // in between).
                        const factory = (globalThis as any).LVGLWasmRuntime;
                        if (!factory) {
                            throw new Error("glue evaluated but LVGLWasmRuntime global not set: " + jsUrl);
                        }
                        (globalThis as any)[globalKey] = factory;
                        LogUtil.Debug("[LVGL-WASM] v" + version + " glue ready" + (attempt > 1 ? " (retry " + attempt + ")" : ""));
                        return;
                    } catch (err) {
                        console.warn("[LVGL-WASM] glue load attempt " + attempt + " failed for " + jsUrl + ": " + (err as Error).message);
                        if (attempt < 4) {
                            await new Promise(res => setTimeout(res, 600));
                        }
                    }
                }
                console.error("[LVGL-WASM] glue load failed for " + jsUrl);
            });
            setGlueLoadChain(myLoad.catch(() => {}));
            return myLoad;
        })();

        return function DirectWasmRuntime(this: any, initCb: any) {
            if (!(this instanceof DirectWasmRuntime)) {
                return new (DirectWasmRuntime as any)(initCb);
            }
            const self = this;
            this.HEAPU8 = new Uint8Array(0);
            this.HEAP32 = new Int32Array(0);
            this.HEAP8 = new Int8Array(0);
            /*
             * `HEAPF32` is the one view the LVGL widget code writes through: `Line.toLVGLCode` puts the
             * `points` array into wasm memory with `HEAPF32.set(valuesArray, ptr >> 2)`. Without it, the
             * proxy below answers the missing property with an **empty function** (`() => {}`), so the call
             * fails as `runtime.wasm.HEAPF32.set is not a function` — a Line widget with `points` then never
             * gets its geometry (mobx logs an uncaught exception in the reaction that creates the widget).
             * Declared here and swapped for a getter on boot, like the other views.
             */
            this.HEAPF32 = new Float32Array(0);
            this.FS = {};
            self.postWorkerToRendererMessage = (data: any) => {
                // C++ EM_ASM_INT bridge calls (getObjectVariableMemberValue,
                // getLvglImageByName, etc.) need synchronous return values.
                // The previous setTimeout wrapper was returning undefined to
                // the C++ caller, silently breaking expression evaluation
                // (e.g. {zones[selected_zone].temperature}).
                // Call initCb synchronously — onWorkerMessage handles bridge
                // calls synchronously (returning values) and delegates init
                // to onWorkerMessageAsync.
                return initCb(data);
            };
            const proxyHandler = {
                get(_t: any, prop: string | symbol) {
                    if (prop === "then") return undefined;
                    if (prop in self) return (self as any)[prop];
                    return () => {};
                }
            };
            const runtimeProxy = new Proxy(this, proxyHandler);

            loadPromise.then(() => {
                // Use ONLY this version's slot — never the shared global, which
                // could hold another version's factory (the original bug).
                const factory = (globalThis as any)[globalKey];
                if (!factory) {
                    console.warn("[wasm] LVGLWasmRuntime not found for v" + version + " — using no-op");
                    if (typeof initCb === "function") setTimeout(() => initCb({ init: true }), 0);
                    return;
                }
                const wasmUrl = jsUrl.replace(/\.js$/, ".wasm");
                (globalThis as any).__lvglWasmUrl = wasmUrl;
                const Module = factory(undefined);
                delete (globalThis as any).__lvglWasmUrl;
                // Wire up C++→JS bridge so expression evaluation works.
                // factory(undefined) leaves postWorkerToRendererMessage unset
                // to avoid premature init in pre.js. Set it here so bridge
                // calls (getObjectVariableMemberValue etc.) can evaluate
                // expressions like {zones[selected_zone].temperature}.
                if (typeof initCb === "function") {
                    Module.postWorkerToRendererMessage = initCb;
                    (Module as any)._syncPostMessage = initCb;
                } else {
                    console.warn("[LVGL-BRIDGE] initCb is not a function, bridge disabled");
                }
                Module.onRuntimeInitialized = () => {
                    // Use getters so HEAP stays in sync with WASM memory growth
                    Object.defineProperty(self, "HEAPU8", {
                        get() { return Module.HEAPU8; }, configurable: true
                    });
                    Object.defineProperty(self, "HEAPU32", {
                        get() { return Module.HEAPU32; }, configurable: true
                    });
                    Object.defineProperty(self, "HEAP32", {
                        get() { return Module.HEAP32; }, configurable: true
                    });
                    Object.defineProperty(self, "HEAP8", {
                        get() { return Module.HEAP8; }, configurable: true
                    });
                    // `HEAPF32` too — `Line.toLVGLCode` writes its `points` through it (see the constructor).
                    Object.defineProperty(self, "HEAPF32", {
                        get() { return Module.HEAPF32; }, configurable: true
                    });
                    if (Module.FS) self.FS = Module.FS;
                    for (const key of Object.keys(Module)) {
                        if (typeof Module[key] === "function") {
                            (self as any)[key] = Module[key].bind(Module);
                        }
                    }
                    if (typeof initCb === "function") setTimeout(() => initCb({ init: true }), 0);
                };
            }).catch(err => {
                console.warn("[wasm] failed to load JS glue:", err.message);
                if (typeof initCb === "function") setTimeout(() => initCb({ init: true }), 0);
            });

            return runtimeProxy;
        } as any;
    }

    // Final fallback: no-op
    if (typeof wasmFlowRuntimeConstructor !== "function") {
        const Noop = function NoopWasmRuntime(this: any, initCb: any) {
            if (!(this instanceof NoopWasmRuntime)) {
                return new (Noop as any)(initCb);
            }
            this.HEAPU8 = new Uint8Array(0);
            this.HEAP32 = new Int32Array(0);
            this.HEAP8 = new Int8Array(0);
            this.HEAPF32 = new Float32Array(0);
            this.FS = {};
            const self = this;
            const p = new Proxy(this, {
                get(_target: any, prop: string | symbol) {
                    if (prop === "then") return undefined;
                    if (prop in self) return (self as any)[prop];
                    return () => {};
                }
            });
            if (typeof initCb === "function") setTimeout(initCb, 0);
            return p;
        } as any;
        return Noop;
    }

    return wasmFlowRuntimeConstructor;
}

////////////////////////////////////////////////////////////////////////////////

export function getLvglBitmapColorFormats(object: IEezObject) {
    return getVersionProperty(object, "bitmapColorFormats");
}

export async function getLvglBitmapSourceFile(
    bitmap: Bitmap,
    fileName: string,
    binFile?: boolean
) {
    const lvglBitmapToSourceFile = getVersionProperty(
        bitmap,
        "lvglBitmapToSourceFile"
    );

    return lvglBitmapToSourceFile(bitmap, fileName, binFile);
}

export function getLvglStylePropName(
    object: IEezObject,
    stylePropName: string
) {
    return getVersionProperty(object, "getLvglStylePropName")(stylePropName);
}

export function getLvglStylePropCode(
    object: IEezObject,
    code: LVGLStylePropCode
) {
    return code[ProjectEditor.getProject(object).settings.general.lvglVersion];
}

export function getLvglCoord(object: IEezObject) {
    return getVersionProperty(object, "LV_COORD");
}

export function getLvglBitmapPtr(
    object: IEezObject,
    wasm: IWasmFlowRuntime,
    bitmapData: BitmapData
) {
    return getVersionProperty(object, "getLvglBitmapPtr")(wasm, bitmapData);
}

export function getLvglFlagCodes(object: IEezObject) {
    return getVersionProperty(object, "getLvglFlagCodes")();
}

export function getLvglDefaultFontBpp(object: IEezObject) {
    return getVersionProperty(object, "defaultFontBpp");
}

export function getLvglEvents(object: IEezObject) {
    return getVersionProperty(object, "LVGL_EVENTS");
}

export function getLvglParts(object: IEezObject) {
    return getVersionProperty(object, "LVGL_PARTS");
}
