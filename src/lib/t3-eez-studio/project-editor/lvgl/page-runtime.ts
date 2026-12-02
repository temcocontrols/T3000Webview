import fs from "fs"
import {
    IReactionDisposer,
    autorun,
    runInAction,
    makeObservable,
    computed,
    observable,
    action
} from "mobx";

import type { Page } from "project-editor/features/page/page";
import type { IWasmFlowRuntime } from "eez-studio-types";
import { getColorRGB } from "eez-studio-shared/color";
import LogUtil from "@common/t3-hvac/Util/LogUtil";
import { ProjectEditor } from "project-editor/project-editor-interface";
import type { Bitmap } from "project-editor/features/bitmap/bitmap";
import type { Font } from "project-editor/features/font/font";
import {
    createObject,
    getAncestorOfType,
    getObjectPathAsString,
    getProjectStore
} from "project-editor/store";
import type { WasmRuntime } from "project-editor/flow/runtime/wasm-runtime";
import type {
    LVGLTabWidget,
    LVGLUserWidgetWidget,
    LVGLWidget
} from "project-editor/lvgl/widgets";
import {
    LVGLVersion,
    Project,
    ProjectType,
    findBitmap,
    findFont,
    findFontByVarName
} from "project-editor/project/project";
import {
    getClassesDerivedFrom,
    getDefaultValue,
    setParent
} from "project-editor/core/object";
import type { LVGLStyle } from "project-editor/lvgl/style";
import type { PageTabState } from "project-editor/features/page/PageEditor";
import {
    getLvglBitmapPtr,
    getLvglEvents,
    getLvglStylePropCode,
    getLvglWasmFlowRuntimeConstructor
} from "project-editor/lvgl/lvgl-versions";
import type { IFlowContext } from "project-editor/flow/flow-interfaces";
import {
    LVGLStylePropCode,
    LVGL_CONSTANTS_ALL,
    LVGL_CONSTANTS_ALL_95
} from "project-editor/lvgl/lvgl-constants";
import {
    BUILT_IN_FONTS,
    pad_bottom_property_info,
    pad_left_property_info,
    pad_right_property_info,
    pad_top_property_info
} from "./style-catalog";
import type { LVGLStyleObjects } from "project-editor/lvgl/style";
import { closestBuiltinFontNames, fontSizeFromName } from "project-editor/lvgl/font-fallback";
import type { Theme } from "project-editor/features/style/theme";
import {
    NamingConvention,
    USER_WIDGET_IDENTIFIER_SEPARATOR,
    getName
} from "project-editor/build/helper";
import { SimulatorLVGLCode } from "project-editor/lvgl/to-lvgl-code";
import { ColorFormat } from "project-editor/features/style/color-format";

////////////////////////////////////////////////////////////////////////////////

interface LVGLCreateContext {
    page: Page;
    pageIndex: number;
    flowState: number;
}

export abstract class LVGLPageRuntime {
    lvglVersion: LVGLVersion;
    wasm: IWasmFlowRuntime;
    toLVGLCode: SimulatorLVGLCode;
    isMounted: boolean = false;
    bitmapsCache: Map<
        Bitmap,
        {
            imageElement: HTMLImageElement;
            bitmapPtr: number;
        }
    >;
    fontsCache: Map<
        Font,
        {
            lvglBinFile: string;
            fontPtr: number;
        }
    >;
    fontAddressToFont: Map<number, Font>;
    /** Preview-only: nearest built-in font pointer per requested device font size. */
    previewFontFallbackCache: Map<number, number> = new Map();
    lvglCreateContext: LVGLCreateContext;
    tick_value_change_obj: number;
    widgetIndexes: number[];
    pointers: number[];
    oldStyleObjMap: Map<LVGLStyle, LVGLStyleObjects>;
    styleObjMap: Map<LVGLStyle, LVGLStyleObjects>;
    themeIndex: number;
    changeColorCallbacks: {
        page: Page | undefined;
        callback: () => void;
    }[];
    stringLiterals: Map<string, number>;
    postCreateCallbacks: (() => void)[];
    buttonMatrixBuffers: {
        mapBuffer: number;
        mapArray: Uint32Array;
        ctrlMapBuffer: number;
    }[];
    _isInsideUserWidget: number;

    constructor(public page: Page) {
        this.lvglVersion = this.project.settings.general.lvglVersion;

        this.reset();

        makeObservable(this, {
            projectStore: computed,
            project: computed
        });
    }

    reset() {
        this.wasm = undefined as any;
        this.toLVGLCode = new SimulatorLVGLCode(
            this,
            this.isLVGLVersion(["9.5.0"])
                ? LVGL_CONSTANTS_ALL_95
                : LVGL_CONSTANTS_ALL
        );
        this.isMounted = false;
        this.bitmapsCache = new Map();
        this.fontsCache = new Map();
        this.fontAddressToFont = new Map();
        this.lvglCreateContext = {
            page: this.page,
            pageIndex: 0,
            flowState: 0
        };        
        this.tick_value_change_obj = 0;
        this.widgetIndexes = [];
        this.pointers = [];
        this.oldStyleObjMap = new Map();
        this.styleObjMap = new Map();
        this.themeIndex = 0;
        this.changeColorCallbacks = [];
        this.stringLiterals = new Map();
        this.postCreateCallbacks = [];
        this.buttonMatrixBuffers = [];
        this._isInsideUserWidget = 0;
    }

    get projectStore() {
        return getProjectStore(this.page);
    }

    get project() {
        return this.projectStore.project;
    }

    get isV9() {
        return this.lvglVersion.startsWith("9.");
    }

    isLVGLVersion(prefixes: string[]): boolean {
        for (const prefix of prefixes) {
            if (this.lvglVersion.startsWith(prefix)) {
                return true;
            }
        }
        return false;
    }

    abstract get isEditor(): boolean;

    abstract mount(): void;
    abstract unmount(): void;

    beginUserWidget(widget: LVGLUserWidgetWidget) {
        this._isInsideUserWidget++;
    }

    get isInsideUserWidget() {
        return this._isInsideUserWidget > 0;
    }

    endUserWidget() {
        this._isInsideUserWidget--;
    }

    getWidgetIndex(object: LVGLWidget | Page) {
        return 0;
    }

    getCreateWidgetIndex(object: LVGLWidget | Page) {
        const widgetIndex = this.getWidgetIndex(object);
        this.widgetIndexes.push(widgetIndex);
        return widgetIndex;
    }

    getLvglStylePropCode(code: LVGLStylePropCode): number {
        return getLvglStylePropCode(this.page, code) ?? 0;
    }

    async preloadImages() {
        const startTime = new Date().getTime();
        const TIMEOUT = 1000;

        const bitmapObjects =
            this.project._assets.maps.name.getAllObjectsOfType("bitmaps");
        bitmapObjects.forEach(
            bitmapObject => (bitmapObject.object as Bitmap).imageElement
        );

        while (true) {
            let loaded = !bitmapObjects.find(
                bitmapObject =>
                    (bitmapObject.object as Bitmap).imageElement == undefined
            );

            if (loaded || new Date().getTime() - startTime > TIMEOUT) {
                break;
            }

            // wait for a while
            await new Promise(resolve => setTimeout(resolve, 10));
        }
    }

    getLvglScreenByName(screenName: string) {
        return (
            this.project._store.lvglIdentifiers.pages
                .filter(page => !page.isUsedAsUserWidget)
                .findIndex(page => page.name == screenName) + 1
        );
    }

    getLvglGroupByName(groupName: string) {
        return this.project.lvglGroups.groups.findIndex(
            group => group.name == groupName
        );
    }

    getLvglStyleByName(styleName: string) {
        return this.projectStore.lvglIdentifiers.styles.findIndex(
            style => style.name == styleName
        );
    }

    getBitmapPtrByName(bitmapName: string) {
        let bitmap = findBitmap(this.project, bitmapName);
        if (!bitmap) {
            // Flow passes a 0-based index into the unique bitmaps list (project.bitmaps).
            // Use project.bitmaps (deduplicated, 36 entries) NOT assetsMap.bitmaps (136 with duplicates).
            const uniqueBitmaps = this.project.bitmaps;
            if (uniqueBitmaps) {
                const idx = parseInt(bitmapName);
                if (!isNaN(idx) && idx >= 0 && idx < uniqueBitmaps.length) {
                    bitmap = findBitmap(this.project, uniqueBitmaps[idx].name);
                }
            }
        }
        const ptr = bitmap ? this.getBitmapPtr(bitmap) : 0;
        return ptr;
    }

    getBitmapPtr(bitmap: Bitmap) {
        let cachedBitmap = this.bitmapsCache.get(bitmap);
        if (!cachedBitmap || cachedBitmap.imageElement != bitmap.imageElement) {
            if (cachedBitmap) {
                this.wasm._free(cachedBitmap.bitmapPtr);
                this.bitmapsCache.delete(bitmap);
            }

            if (!bitmap.imageElement) {
                return 0;
            }

            // LVGL ARGB8888 (cf 0x10) expects BGR byte order (blue, green, red,
            // alpha) in memory. The default bitmapColorFormat is often "RGB565"
            // (inherited from colorFormat on device import), which makes
            // getBitmapData emit RGB order → rendered images get their R/B
            // channels swapped (blue icons like fan_small appear orange). Force
            // BGR here so the WASM runtime decodes image pixels correctly.
            const bitmapData = ProjectEditor.getBitmapData(bitmap, 32, "BGR");

            let bitmapPtr = getLvglBitmapPtr(this.page, this.wasm, bitmapData);

            cachedBitmap = {
                imageElement: bitmap.imageElement,
                bitmapPtr
            };

            this.bitmapsCache.set(bitmap, cachedBitmap);
        }

        return cachedBitmap.bitmapPtr;
    }

    getFontPtrByName(fontName: string) {
        if (fontName.startsWith("MONTSERRAT_")) {
            const fontNamePtr = this.wasm.stringToNewUTF8(fontName);
            const fontPtr = this.wasm._lvglGetBuiltinFontPtr(fontNamePtr);
            this.wasm._free(fontNamePtr);
            return fontPtr;
        }

        const font = findFont(this.project, fontName);
        if (font) {
            // getFontPtr falls back to the nearest built-in when the font has
            // nothing to rasterize here.
            return this.getFontPtr(font);
        }

        return this.previewBuiltinFontPtrForSize(fontSizeFromName(fontName));
    }

    getFontPtr(font: Font) {
        const exact = this.getFontPtrExact(font);
        if (exact) {
            return exact;
        }

        // Preview fallback for a device font that cannot be rasterized here: the
        // panel's own compiled fonts (e.g. "Arial80" = ui_font_Arial80 in the
        // firmware) have no LVGL binary and no TTF in the project. The EXPORT is
        // correct (it keeps the device font name); only the editor needs help, so
        // draw at the nearest built-in size instead of LVGL's tiny default.
        const size =
            Number(font?.source?.size) || fontSizeFromName(font?.name || "");
        return size > 0 ? this.previewBuiltinFontPtrForSize(size) : 0;
    }

    /** Nearest built-in font the WASM runtime actually has, cached per size. */
    previewBuiltinFontPtrForSize(size: number): number {
        const cached = this.previewFontFallbackCache.get(size);
        if (cached !== undefined) {
            return cached;
        }
        let fontPtr = 0;
        for (const name of closestBuiltinFontNames(size, BUILT_IN_FONTS)) {
            const fontNamePtr = this.wasm.stringToNewUTF8(name);
            fontPtr = this.wasm._lvglGetBuiltinFontPtr(fontNamePtr);
            this.wasm._free(fontNamePtr);
            if (fontPtr) {
                break;
            }
        }
        this.previewFontFallbackCache.set(size, fontPtr);
        return fontPtr;
    }

    getFontPtrExact(font: Font) {
        try {
            let cashedFont;
            
            if (!font.lvglUseFreeType) {
                // During save, autorun may fire with plain toJS-converted
                // font objects that lack methods.
                if (typeof font.getLvglBinFile !== "function") {
                    return 0;
                }

                cashedFont = this.fontsCache.get(font);

                const lvglBinFile = font.getLvglBinFile();

                if (!cashedFont || cashedFont.lvglBinFile != lvglBinFile) {
                    if (cashedFont) {
                        this.wasm._lvglFreeFont(cashedFont.fontPtr);
                        this.fontsCache.delete(font);
                        this.fontAddressToFont.delete(cashedFont.fontPtr);
                    }

                    if (lvglBinFile) {
                        const bin = Buffer.from(lvglBinFile, "base64");

                        const fontMemPtr = this.wasm._malloc(bin.length);
                        console.log(
                            `[getFontPtr] ${font.name}: bin.length=${bin.length} ` +
                            `fontMemPtr=${fontMemPtr} ` +
                            `_malloc=${typeof this.wasm._malloc} ` +
                            `stringToNewUTF8=${typeof this.wasm.stringToNewUTF8} ` +
                            `_lvglLoadFont=${typeof this.wasm._lvglLoadFont}`
                        );
                        if (!fontMemPtr) {
                            console.error(`[getFontPtr] ${font.name}: _malloc returned 0`);
                            return 0;
                        }
                        for (let i = 0; i < bin.length; i++) {
                            this.wasm.HEAP8[fontMemPtr + i] = bin[i];
                        }

                        const fontPathStr = this.wasm.stringToNewUTF8("M:" + fontMemPtr);
                        console.log(
                            `[getFontPtr] ${font.name}: fontPathStr=${fontPathStr} ` +
                            `path="M:${fontMemPtr}"`
                        );

                        let fallbackUserFont = 0;
                        let fallbackBuiltinFont = -1;
                        if (font.lvglFallbackFont) {
                            if (font.lvglFallbackFont.startsWith("ui_font_")) {
                                const fallbackFont = findFontByVarName(
                                    this.project,
                                    font.lvglFallbackFont
                                );

                                if (fallbackFont) {
                                    fallbackUserFont = this.getFontPtr(fallbackFont);
                                }
                            } else if (font.lvglFallbackFont.startsWith("lv_font_")) {
                                fallbackBuiltinFont = BUILT_IN_FONTS.indexOf(
                                    font.lvglFallbackFont
                                        .slice("lv_font_".length)
                                        .toUpperCase()
                                );
                            }
                        }

                        let fontPtr = this.wasm._lvglLoadFont(
                            fontPathStr,
                            fallbackUserFont,
                            fallbackBuiltinFont
                        );
                        console.log(
                            `[getFontPtr] ${font.name}: _lvglLoadFont returned fontPtr=${fontPtr}`
                        );

                        this.wasm._free(fontPathStr);

                        this.wasm._free(fontMemPtr);

                        cashedFont = {
                            lvglBinFile,
                            fontPtr
                        };

                        this.fontsCache.set(font, cashedFont);
                        this.fontAddressToFont.set(fontPtr, font);
                    }
                }
            } else {
                cashedFont = this.fontsCache.get(font);

                let fontSize = font.source!.size || 16;
                let lvglBinFile = `fontSize=${fontSize};renderMode=${font.lvglFreeTypeRenderMode};style=${font.lvglFreeTypeStyle}`;

                if (!cashedFont || cashedFont.lvglBinFile != lvglBinFile) {
                    // read font file from font.source.filePath to Uint8Array variable using fs.readFileSync code
                    const fontFileBuffer = fs.readFileSync( this.project._store.getAbsoluteFilePath(font.source!.filePath));
                    const fontFileUint8Array = new Uint8Array(fontFileBuffer);
                    
                    const fsFilePath = `/runtime_font_${font.name}_${fontSize}.ttf`;

                    this.wasm.FS.writeFile(fsFilePath, fontFileUint8Array);

                    const renderMode: number =
                        font.lvglFreeTypeRenderMode == "OUTLINE" ? 1 : 0;
                    
                    const style: number = 
                        font.lvglFreeTypeStyle == "BOLD" ? 1 << 1 : 
                        font.lvglFreeTypeStyle == "ITALIC" ? 1 << 0 :
                        font.lvglFreeTypeStyle == "BOLD_ITALIC" ? (1 << 1) | (1 << 0) : 0;

                    const fontPtr = this.wasm._lvglCreateFreeTypeFont(
                        this.wasm.stringToNewUTF8(fsFilePath), 
                        fontSize,
                        renderMode,
                        style
                    );

                    cashedFont = {
                        lvglBinFile,
                        fontPtr
                    };

                    this.fontsCache.set(font, cashedFont);
                    this.fontAddressToFont.set(fontPtr, font);
                }
            }

            if (cashedFont) {
                return cashedFont.fontPtr;
            }

            return 0;
        } catch (err) {
            console.error("Error in getFontPtr:", err);
            return 0;
        }
    }

    allocateUTF8(str: string, free: boolean) {
        const stringPtr = this.wasm.stringToNewUTF8(str);
        if (free) {
            this.pointers.push(stringPtr);
        }
        return stringPtr;
    }

    allocateInt32Array(arr: number[], free: boolean) {
        const ptr = this.wasm._malloc(arr.length * 4);
        if (free) {
            this.pointers.push(ptr);
        }
        this.wasm.HEAP32.set(arr, ptr / 4);
        return ptr;
    }

    freePointers(pointers: number[]) {
        for (const ptr of pointers) {
            this.wasm._free(ptr);
        }
    }

    static detachRuntimeFromPage(page: Page) {
        runInAction(() => {
            const runtime = page._lvglRuntime;
            if (!runtime) {
                return;
            }

            if (page._lvglObj != undefined) {
                //runtime.wasm._lvglDeleteObject(page._lvglObj);
                page._lvglObj = undefined;

                page._lvglWidgets.forEach(
                    widget => (widget._lvglObj = undefined)
                );
            }

            page._lvglRuntime = undefined;
        });
    }

    createStyles() {
        for (const [style, lvglStyleObjects] of this.styleObjMap.entries()) {
            this.oldStyleObjMap.set(style, lvglStyleObjects);
        }

        this.styleObjMap.clear();

        for (const style of this.projectStore.lvglIdentifiers.styles) {
            const lvglStyleObjects = style.lvglCreateStyles(this);
            this.styleObjMap.set(style, lvglStyleObjects);
        }
    }

    deleteStyles() {
        for (const [style, lvglStyleObjects] of this.oldStyleObjMap.entries()) {
            style.lvglDeleteStyles(this, lvglStyleObjects);
        }

        this.oldStyleObjMap.clear();
    }

    addStyle(targetObj: number, styleIndex: number) {
        const lvglStyle = this.projectStore.lvglIdentifiers.styles[styleIndex];
        if (lvglStyle) {
            lvglStyle.lvglAddStyleToObject(this, targetObj);
        }
    }

    removeStyle(targetObj: number, styleIndex: number) {
        const lvglStyle = this.projectStore.lvglIdentifiers.styles[styleIndex];
        if (lvglStyle) {
            lvglStyle.lvglRemoveStyleFromObject(this, targetObj);
        }
    }

    setColorTheme(themeName: string) {
        const themeIndex = this.project.themes.findIndex(
            theme => theme.name == themeName
        );
        this.themeIndex = themeIndex != -1 ? themeIndex : 0;

        this.changeColorCallbacks.forEach(callback => callback.callback());

        if (this instanceof LVGLPageViewerRuntime) {
            for (const pageState of this.pageStates.values()) {
                if (pageState.nonActivePageViewerRuntime) {
                    pageState.nonActivePageViewerRuntime.changeColorCallbacks.forEach(
                        callback => callback.callback()
                    );
                    if (
                        pageState.nonActivePageViewerRuntimeWasm &&
                        pageState.nonActivePageViewerRuntimePageObj
                    ) {
                        pageState.nonActivePageViewerRuntimeWasm._lvglObjInvalidate(
                            pageState.nonActivePageViewerRuntimePageObj
                        );
                    }
                }
                if (pageState.pageObj) {
                    this.wasm._lvglObjInvalidate(pageState.pageObj);
                }
            }
        }
    }

    getThemedColorInProject(colorValue: string): string | undefined {
        let selectedTheme;

        if (this.isEditor) {
            selectedTheme =
                this.projectStore.navigationStore?.selectedThemeObject.get() as Theme;
            if (!selectedTheme) {
                selectedTheme = this.project.themes[0];
            }
        } else {
            let themeIndex = 0;
            if (this instanceof LVGLNonActivePageViewerRuntime) {
                const lgvlPageRuntime = (
                    this.projectStore.runtime as WasmRuntime
                ).lgvlPageRuntime;
                if (lgvlPageRuntime) {
                    themeIndex = lgvlPageRuntime.themeIndex;
                }
            } else {
                themeIndex = this.themeIndex;
            }

            selectedTheme = this.project.themes[themeIndex];
        }

        if (!selectedTheme) {
            return undefined;
        }

        let index = this.project.colorToIndexMap.get(colorValue);
        if (index === undefined) {
            return undefined;
        }

        return selectedTheme.colors[index];
    }

    parseColor(color: string) {
        let cf = ColorFormat.parse(color, this.project, (color: string) => {
            return this.getThemedColorInProject(color);
        });

        let rgb = cf.getRgb();

        // result is in BGR format
        let result = (rgb.b << 0) | (rgb.g << 8) | (rgb.r << 16) | (255 << 24);

        // signed to unsigned
        result = result >>> 0;

        return { colorNum: result, isFromTheme: cf.isUsingThemeColor };
    }

    getColorNum(color: string) {
        const { colorNum } = this.parseColor(color);
        return colorNum;
    }

    lvglSetAndUpdateColor(
        color: string,
        callback: (wasm: IWasmFlowRuntime, colorNum: number) => void
    ) {
        const { colorNum, isFromTheme } = this.parseColor(color);
        callback(this.wasm, colorNum);
        if (isFromTheme && !this.isEditor) {
            this.changeColorCallbacks.push({
                page: this.page,
                callback: () => {
                    const { colorNum } = this.parseColor(color);
                    callback(this.wasm, colorNum);
                }
            });
        }
    }

    lvglSetAndUpdateStyleColor(
        color: string,
        callback: (wasm: IWasmFlowRuntime, colorNum: number) => void
    ) {
        const { colorNum, isFromTheme } = this.parseColor(color);
        callback(this.wasm, colorNum);
        if (isFromTheme && !this.isEditor) {
            this.changeColorCallbacks.push({
                page: undefined,
                callback: () => {
                    const { colorNum } = this.parseColor(color);
                    callback(this.wasm, colorNum);
                }
            });
        }
    }

    lvglUpdateColor(
        color: string,
        callback: (wasm: IWasmFlowRuntime, colorNum: number) => void
    ) {
        const { isFromTheme } = this.parseColor(color);
        if (isFromTheme && !this.isEditor) {
            this.changeColorCallbacks.push({
                page: this.page,
                callback: () => {
                    const { colorNum } = this.parseColor(color);
                    callback(this.wasm, colorNum);
                }
            });
        }
    }

    registerGroupWidget(group: string, groupIndex: number, obj: number) {}

    addPostCreateCallback(callback: () => void) {
        this.postCreateCallbacks.push(callback);
    }

    stringLiteral(str: string) {
        let strPtr = this.stringLiterals.get(str);
        if (!strPtr) {
            strPtr = this.wasm.stringToNewUTF8(str);
            this.stringLiterals.set(str, strPtr);
        }
        return strPtr;
    }

    addTickCallback(callback: (flowState: number) => void) {}

    addEventHandler(
        obj: number,
        eventName: string,
        callback: (event: number) => void
    ) {}

    lvglOnEventHandler(obj: number, eventCode: number, event: number) {}

    addButtonMatrixBuffers(mapBuffer: number, mapArray: Uint32Array, ctrlMapBuffer: number) {
        this.buttonMatrixBuffers.push({
            mapBuffer,
            mapArray,
            ctrlMapBuffer
        });
    }

    freeAllButtonMatrixBuffers() {
        for (const buffers of this.buttonMatrixBuffers) {
            buffers.mapArray
                    .slice(0, -1)
                    .forEach(value => this.wasm._free(value));

            this.wasm._free(buffers.mapBuffer);

            if (buffers.ctrlMapBuffer) {
                this.wasm._free(buffers.ctrlMapBuffer);
            }
        }

        this.buttonMatrixBuffers = [];
    }
}

////////////////////////////////////////////////////////////////////////////////

export class LVGLPageEditorRuntime extends LVGLPageRuntime {
    autorRunDispose: IReactionDisposer | undefined;
    dispose2: IReactionDisposer | undefined;
    requestAnimationFrameId: number | undefined;
    wasError: boolean = false;
    ctxPage: Page | undefined;

    constructor(
        page: Page,
        public ctx: CanvasRenderingContext2D,
        private flowContext: IFlowContext
    ) {
        super(page);

        makeObservable(this, {
            displayWidth: computed,
            displayHeight: computed
        });
    }

    get isEditor() {
        return true;
    }

    get displayWidth() {
        let width = this.page.width;
        if (typeof width != "number" || isNaN(width) || width < 1) {
            width = 1;
        }
        return width;
    }

    get displayHeight() {
        let height = this.page.height;
        if (typeof height != "number" || isNaN(height) || height < 1) {
            height = 1;
        }
        return height;
    }

    mount() {
        if (this.isMounted) {
            return;
        }

        LogUtil.Debug("[wasm] mount starting, lvglVersion:", this.lvglVersion);
        const ctor = getLvglWasmFlowRuntimeConstructor(this.lvglVersion);
        LogUtil.Debug("[wasm] got constructor, type:", typeof ctor);
        const wasm = ctor(
            async () => {
                LogUtil.Debug("[wasm] initCallback fired, wasm:", !!this.wasm, "display:", this.displayWidth, this.displayHeight);
                await this.preloadImages();

                if (this.wasm != wasm) {
                    console.log("[wasm] wasm mismatch, aborting");
                    return;
                }

                runInAction(() => {
                    this.page._lvglRuntime = this;
                    this.page._lvglObj = undefined;
                });

                this.wasm._init(
                    0,
                    0,
                    0,
                    0,
                    this.displayWidth,
                    this.displayHeight,
                    this.project.settings.general.darkTheme,
                    -(new Date().getTimezoneOffset() / 60) * 100,
                    false
                );
                LogUtil.Debug("[wasm] _init done");

                // lv_bin_decoder_init() is only called in flowInit (worker),
                // not in the main thread (where is_editor=true, flowInit skipped).
                // Without it, LVGL 9.2 can't decode binary image format (magic 0x19).
                if (typeof this.wasm._lv_bin_decoder_init === "function") {
                    this.wasm._lv_bin_decoder_init();
                }

                // Register project bitmaps into WASM for flow imageSetSrc
                // Flow expects lv_image_dsc_t { header(4), data_size(4), data_ptr(4) } + pixel data
                // Registered by assets-map index (flow passes "0","1",... which are indices into assetsMap.bitmaps)
                const assetsMap = (this.projectStore.runtime as any)?.assetsMap;
                // Attach assetsMap to the WASM instance so expression evaluation
                // (getExpressionPropertyData) can find flowIndexes/componentIndexes
                // to register tick callbacks for expression properties like
                // {zones[selected_zone].temperature}.
                (this.wasm as any).assetsMap = assetsMap;
                LogUtil.Debug("[LVGL-EDITOR] assetsMap attached to wasm | hasFlowIndexes:", !!assetsMap?.flowIndexes);
                if (typeof this.wasm._eez_flow_add_images === "function") {
                    const bitmapNames: string[] = assetsMap?.bitmaps || [];
                    if (bitmapNames.length > 0) {
                        const numImages = bitmapNames.length;
                        const imagesPtr = this.wasm._malloc(numImages * 8);
                        const LV_IMAGE_HEADER_MAGIC = 0x19;
                        const dataCache = new Map<string, number>();
                        for (let i = 0; i < bitmapNames.length; i++) {
                            const name = bitmapNames[i];
                            let imgDscPtr = dataCache.get(name);
                            if (imgDscPtr === undefined) {
                                const bitmap = findBitmap(this.project, name);
                                if (bitmap) {
                                    // BGR byte order required for LVGL ARGB8888 (see getBitmapPtr).
                                    const bitmapData = ProjectEditor.getBitmapData(bitmap, 32, "BGR");
                                    let cf = 0x10;
                                    if (bitmapData.bpp === 24) cf = 0x11;
                                    else if (bitmapData.bpp === 16) cf = 0x09;
                                    const header = (LV_IMAGE_HEADER_MAGIC << 0) | (cf << 8) | 0;
                                    imgDscPtr = this.wasm._malloc(12 + bitmapData.pixels.length);
                                    this.wasm.HEAP32[(imgDscPtr >> 2) + 0] = header;
                                    this.wasm.HEAP32[(imgDscPtr >> 2) + 1] = bitmapData.pixels.length;
                                    this.wasm.HEAP32[(imgDscPtr >> 2) + 2] = imgDscPtr + 12;
                                    for (let j = 0; j < bitmapData.pixels.length; j++) {
                                        this.wasm.HEAP8[imgDscPtr + 12 + j] = bitmapData.pixels[j];
                                    }
                                } else {
                                    // fallback 1x1 black image
                                    imgDscPtr = this.wasm._malloc(12 + 4);
                                    this.wasm.HEAP32[(imgDscPtr >> 2) + 0] = (LV_IMAGE_HEADER_MAGIC << 0) | (0x10 << 8);
                                    this.wasm.HEAP32[(imgDscPtr >> 2) + 1] = 4;
                                    this.wasm.HEAP32[(imgDscPtr >> 2) + 2] = imgDscPtr + 12;
                                    this.wasm.HEAP32[(imgDscPtr >> 2) + 3] = 0;
                                }
                                dataCache.set(name, imgDscPtr);
                            }
                            this.wasm.HEAP32[(imagesPtr >> 2) + i * 2] = this.wasm.stringToNewUTF8(String(i));
                            this.wasm.HEAP32[(imagesPtr >> 2) + i * 2 + 1] = imgDscPtr;
                        }
                        this.wasm._eez_flow_add_images(imagesPtr, numImages);
                        console.log("[wasm] registered", numImages, "images (by assets map index)");
                    } else {
                        LogUtil.Debug("[wasm] no bitmaps in assets map — skipping registration");
                    }
                } else {
                    console.log("[wasm] _eez_flow_add_images NOT FOUND — old WASM");
                }

                this.requestAnimationFrameId = window.requestAnimationFrame(
                    this.tick
                );
                LogUtil.Debug("[wasm] tick started");

                this.autorRunDispose = autorun(() => {
                    if (!this.isMounted) {
                        return;
                    }

                    this.project._store.lastRevision;

                    if (this.wasError) {
                        setTimeout(() => {
                            this.unmount();
                            this.wasError = false;
                            this.mount();
                        });
                        return;
                    }

                    if (this.dispose2) {
                        this.dispose2();
                        this.dispose2 = undefined;
                    }

                    try {
                        // set all _lvglObj to undefined
                        runInAction(() => {
                            this.page._lvglWidgets.forEach(
                                widget => (widget._lvglObj = undefined)
                            );
                        });

                        this.wasm._lvglClearTimeline();

                        const pointers = this.pointers.slice();
                        this.pointers = [];

                        this.freeAllButtonMatrixBuffers();

                        this.createStyles();

                        const pageObj = this.page.lvglCreate(this, 0);
                        if (pageObj == null) {
                            console.error("pageObj is null/undefined");
                            return;
                        }

                        for (const callback of this.postCreateCallbacks) {
                            callback();
                        }
                        this.postCreateCallbacks = [];

                        const editor =
                            this.projectStore.editorsStore.getEditorByObject(
                                this.page
                            );
                        if (editor) {
                            const pageTabState = editor.state as PageTabState;
                            if (pageTabState?.timeline?.isEditorActive) {
                                this.wasm._lvglSetTimelinePosition(
                                    pageTabState.timeline.position
                                );
                            }
                        }

                        this.wasm._lvglScreenLoad(-1, pageObj);

                        runInAction(() => {
                            if (this.page._lvglObj != undefined) {
                                this.wasm._lvglDeleteObject(this.page._lvglObj);
                            }
                            this.page._lvglObj = pageObj;
                        });

                        this.freePointers(pointers);

                        this.deleteStyles();

                        this.dispose2 = autorun(() => {
                            for (const objectAdapter of this.flowContext
                                .viewState.selectedObjects) {
                                const tabWidget =
                                    getAncestorOfType<LVGLTabWidget>(
                                        objectAdapter.object,
                                        ProjectEditor.LVGLTabWidgetClass
                                            .classInfo
                                    );
                                if (tabWidget) {
                                    const tabviewWidget = tabWidget.tabview;
                                    if (tabviewWidget) {
                                        const tabIndex = tabWidget.tabIndex;
                                        if (tabIndex != -1) {
                                            runInAction(() => {
                                                tabviewWidget._selectedTabIndex =
                                                    tabIndex;
                                            });
                                        }
                                    }
                                }
                            }
                        });

                        if (this.ctxPage != undefined && this.ctxPage != this.page) {
                            this.ctx.fillStyle = "#FFFFFF";
                            this.ctx.fillRect(0, 0, this.displayWidth, this.displayHeight);
                        }
                    } catch (e) {
                        console.error(e);
                        this.wasError = true;
                    }
                });
            }
        );

        this.wasm = wasm;
        this.isMounted = true;
        LogUtil.Debug("[wasm] mount complete, wasm set, isMounted=true");
    }

    tick = () => {
        if (!this.isMounted) return;
        try {
            this.wasm._mainLoop();

            var buf_addr = this.wasm._getSyncedBuffer();
            if (buf_addr != 0) {
                const screen = new Uint8ClampedArray(
                    this.wasm.HEAPU8.subarray(
                        buf_addr,
                        buf_addr + this.displayWidth * this.displayHeight * 4
                    )
                );

                var imgData = new ImageData(
                    screen,
                    this.displayWidth,
                    this.displayHeight
                );

                this.ctx.putImageData(
                    imgData,
                    0,
                    0,
                    0,
                    0,
                    this.displayWidth,
                    this.displayHeight
                );
                this.ctxPage = this.page;
            } else {
                if (this.wasError) {
                    this.ctx.clearRect(0, 0, this.displayWidth, this.displayHeight);
                }
            }

            this.requestAnimationFrameId = window.requestAnimationFrame(this.tick);
        } catch { /* canvas detached during unmount */ }
    };

    unmount() {
        if (!this.isMounted) {
            return;
        }

        if (this.requestAnimationFrameId != undefined) {
            window.cancelAnimationFrame(this.requestAnimationFrameId);
            this.requestAnimationFrameId = undefined;
        }

        if (this.autorRunDispose) {
            this.autorRunDispose();
            this.autorRunDispose = undefined;
        }

        if (this.dispose2) {
            this.dispose2();
            this.dispose2 = undefined;
        }

        super.reset();

        LVGLPageRuntime.detachRuntimeFromPage(this.page);
    }
}

////////////////////////////////////////////////////////////////////////////////

export class LVGLNonActivePageViewerRuntime extends LVGLPageRuntime {
    requestAnimationFrameId: number | undefined;

    mountToLvglPageRuntimeInterval: any;

    constructor(
        page: Page,
        public displayWidth: number,
        public displayHeight: number,
        public ctx: CanvasRenderingContext2D
    ) {
        super(page);
    }

    get isEditor() {
        return false;
    }

    mount() {
        this.wasm = getLvglWasmFlowRuntimeConstructor(this.lvglVersion)(
            async () => {
                runInAction(() => {
                    this.page._lvglRuntime = this;
                    this.page._lvglObj = undefined;
                });

                this.wasm._init(
                    0,
                    0,
                    0,
                    0,
                    this.page.width,
                    this.page.height,
                    this.project.settings.general.darkTheme,
                    -(new Date().getTimezoneOffset() / 60) * 100,
                    false
                );

                // lv_bin_decoder_init() for LVGL 9.2 binary image decoding
                if (typeof this.wasm._lv_bin_decoder_init === "function") {
                    this.wasm._lv_bin_decoder_init();
                }

                this.requestAnimationFrameId = window.requestAnimationFrame(
                    this.tick
                );

                this.createStyles();

                const pageObj = this.page.lvglCreate(this, 0);
                this.wasm._lvglScreenLoad(-1, pageObj);
                runInAction(() => {
                    this.page._lvglRuntime = this;
                    this.page._lvglObj = pageObj;
                });

                this.mountToLvglPageRuntimeInterval = setInterval(() => {
                    const lgvlPageRuntime = (
                        this.projectStore.runtime as WasmRuntime
                    ).lgvlPageRuntime;

                    if (lgvlPageRuntime) {
                        clearInterval(this.mountToLvglPageRuntimeInterval);
                        this.mountToLvglPageRuntimeInterval = undefined;

                        lgvlPageRuntime.onNonActivePageViewRuntimeMounted(
                            this,
                            this.wasm,
                            pageObj
                        );
                    }
                }, 10);
            }
        );
        this.isMounted = true;
    }

    tick = () => {
        this.wasm._mainLoop();

        var buf_addr = this.wasm._getSyncedBuffer();
        if (buf_addr != 0) {
            const screen = new Uint8ClampedArray(
                this.wasm.HEAPU8.subarray(
                    buf_addr,
                    buf_addr + this.displayWidth * this.displayHeight * 4
                )
            );

            var imgData = new ImageData(
                screen,
                this.displayWidth,
                this.displayHeight
            );

            this.ctx.putImageData(
                imgData,
                0,
                0,
                0,
                0,
                this.displayWidth,
                this.displayHeight
            );
        }

        this.requestAnimationFrameId = window.requestAnimationFrame(this.tick);
    };

    unmount() {
        if (this.requestAnimationFrameId != undefined) {
            window.cancelAnimationFrame(this.requestAnimationFrameId);
        }

        if (this.mountToLvglPageRuntimeInterval) {
            clearInterval(this.mountToLvglPageRuntimeInterval);
            this.mountToLvglPageRuntimeInterval = undefined;
        }

        if (
            this.projectStore.runtime instanceof ProjectEditor.WasmRuntimeClass
        ) {
            if (this.projectStore.runtime.lgvlPageRuntime) {
                this.projectStore.runtime.lgvlPageRuntime.onNonActivePageViewRuntimeUnmounted(
                    this
                );
            }
        }

        this.isMounted = false;
    }
}

////////////////////////////////////////////////////////////////////////////////

export class LVGLPageViewerRuntime extends LVGLPageRuntime {
    reactionDispose: IReactionDisposer | undefined;
    pageStates = new Map<
        Page,
        {
            page: Page;
            pageObj: number;
            nonActivePageViewerRuntime:
                | LVGLNonActivePageViewerRuntime
                | undefined;
            nonActivePageViewerRuntimeWasm: IWasmFlowRuntime | undefined;
            nonActivePageViewerRuntimePageObj: number;
            activeObjects: number[] | undefined;
            nonActiveObjects: number[] | undefined;
            widgetIndexes: number[];
        }
    >();
    pageGroupWidgets = new Map<
        Page,
        {
            group: string;
            groupIndex: number;
            obj: number;
        }[]
    >();
    lvglGroupObjects: number[] = [];
    userWidgetsStack: LVGLUserWidgetWidget[] = [];
    nextWidgetIndex = -1;
    tickCallbacks: {
        page: Page;
        flowState: number;
        callback: (flowState: number) => void;
    }[] = [];
    eventHandlers: {
        page: Page;
        obj: number;
        eventCode: number;
        callback: (event: number) => void;
    }[] = [];

    constructor(private runtime: WasmRuntime) {
        super(runtime.selectedPage);
        this.wasm = runtime.worker.wasm;
        // Attach assetsMap to the WASM module immediately, before any
        // lvglCreateScreen messages arrive from the worker during _init().
        // Otherwise, getExpressionPropertyData fails and all tick callbacks
        // (hiddenFlag, text, value, disabledState) are silently skipped for
        // the first page, causing images/user-widgets to never update.
        (this.wasm as any).assetsMap = (this.runtime as any).assetsMap;

        this.pages.forEach(page =>
            this.pageStates.set(page, {
                page,
                pageObj: 0,
                nonActivePageViewerRuntime: undefined,
                nonActivePageViewerRuntimeWasm: undefined,
                nonActivePageViewerRuntimePageObj: 0,
                activeObjects: undefined,
                nonActiveObjects: undefined,
                widgetIndexes: []
            })
        );
    }

    get pages() {
        const pages: Page[] = [];

        function enumInProject(project: Project) {
            pages.push(...project.userPages);
            for (const importDirective of project.settings.general.imports) {
                if (importDirective.project) {
                    enumInProject(importDirective.project);
                }
            }
        }

        enumInProject(this.runtime.projectStore.project);

        return pages;
    }

    get isEditor() {
        return false;
    }

    override registerGroupWidget(
        group: string,
        groupIndex: number,
        obj: number
    ) {
        let groupWidgets = this.pageGroupWidgets.get(this.page);
        if (!groupWidgets) {
            groupWidgets = [];
            this.pageGroupWidgets.set(this.page, groupWidgets);
        }
        groupWidgets.push({
            group,
            groupIndex,
            obj
        });
    }

    async mount() {
        // Attach build assetsMap to the WASM module for lvglCreate access
        const assetsMap = (this.runtime as any).assetsMap;
        (this.wasm as any).assetsMap = assetsMap;
        

        // Register project bitmaps into WASM memory for flow imageSetSrc.
        // MUST match the 12-byte format used by LVGLPageEditorRuntime.mount():
        //   HEAP32[0] = magic(8) | cf(8) | flags(16)   (lv_image_header_t)
        //   HEAP32[1] = data_size
        //   HEAP32[2] = pointer to pixel data (at offset 12)
        //   pixels start at byte offset 12
        if (typeof this.wasm._eez_flow_add_images === "function") {
            const bitmapNames: string[] = assetsMap?.bitmaps || [];
            if (bitmapNames.length > 0) {
                const numImages = bitmapNames.length;
                const imagesPtr = this.wasm._malloc(numImages * 8);
                const LV_IMAGE_HEADER_MAGIC = 0x19;
                const dataCache = new Map<string, number>();
                for (let i = 0; i < bitmapNames.length; i++) {
                    const name = bitmapNames[i];
                    let imgDscPtr = dataCache.get(name);
                    if (imgDscPtr === undefined) {
                        const bitmap = findBitmap(this.project, name);
                        if (bitmap) {
                            // BGR byte order required for LVGL ARGB8888 (see getBitmapPtr).
                            const bitmapData = ProjectEditor.getBitmapData(bitmap, 32, "BGR");
                            let cf = 0x10; // LV_COLOR_FORMAT_ARGB8888
                            if (bitmapData.bpp === 24) cf = 0x11;
                            else if (bitmapData.bpp === 16) cf = 0x09;
                            const header = (LV_IMAGE_HEADER_MAGIC << 0) | (cf << 8) | 0;
                            imgDscPtr = this.wasm._malloc(12 + bitmapData.pixels.length);
                            this.wasm.HEAP32[(imgDscPtr >> 2) + 0] = header;
                            this.wasm.HEAP32[(imgDscPtr >> 2) + 1] = bitmapData.pixels.length;
                            this.wasm.HEAP32[(imgDscPtr >> 2) + 2] = imgDscPtr + 12;
                            for (let j = 0; j < bitmapData.pixels.length; j++) {
                                this.wasm.HEAP8[imgDscPtr + 12 + j] = bitmapData.pixels[j];
                            }
                        } else {
                            // fallback 1x1 black image
                            imgDscPtr = this.wasm._malloc(12 + 4);
                            this.wasm.HEAP32[(imgDscPtr >> 2) + 0] = (LV_IMAGE_HEADER_MAGIC << 0) | (0x10 << 8);
                            this.wasm.HEAP32[(imgDscPtr >> 2) + 1] = 4;
                            this.wasm.HEAP32[(imgDscPtr >> 2) + 2] = imgDscPtr + 12;
                            this.wasm.HEAP32[(imgDscPtr >> 2) + 3] = 0;
                        }
                        dataCache.set(name, imgDscPtr);
                    }
                    this.wasm.HEAP32[(imagesPtr >> 2) + i * 2] = this.wasm.stringToNewUTF8(String(i));
                    this.wasm.HEAP32[(imagesPtr >> 2) + i * 2 + 1] = imgDscPtr;
                }
                this.wasm._eez_flow_add_images(imagesPtr, numImages);
            }
        }

        this.lvglGroupObjects = [];

        // init themes
        {
            let themeNamesPtr = this.wasm._malloc(this.project.themes.length * 4);

            let themeColorsPtr = this.wasm._malloc(
                this.project.colors.length * this.project.themes.length * 4
            );

            for (let i = 0; i < this.project.themes.length; i++) {
                const theme = this.project.themes[i];

                const themeNamePtr = this.wasm.stringToNewUTF8(theme.name);
                this.wasm.HEAP32[themeNamesPtr / 4 + i] = themeNamePtr;

                for (let j = 0; j < this.project.colors.length; j++) {
                    const colorValue = theme.colors[j];
                    const rgb = getColorRGB(colorValue);

                    // result is in BGR format
                    let colorNum =
                        (rgb.b << 0) | (rgb.g << 8) | (rgb.r << 16) | (255 << 24);

                    // signed to unsigned
                    colorNum = colorNum >>> 0;

                    this.wasm.HEAP32[themeColorsPtr / 4 + i * this.project.colors.length + j] = colorNum;
                }
            }

            this.wasm._eez_flow_init_themes(themeNamesPtr, this.project.themes.length, 0, themeColorsPtr, this.project.colors.length);
        }

        // create groups
        for (const group of this.project.lvglGroups.groups) {
            const groupObj = this.wasm._lvglCreateGroup();

            this.lvglGroupObjects.push(groupObj);

            if (
                group.name ==
                this.project.lvglGroups.defaultGroupForEncoderInSimulator
            ) {
                this.wasm._lvglSetEncoderGroup(groupObj);
            }

            if (
                group.name ==
                this.project.lvglGroups.defaultGroupForKeyboardInSimulator
            ) {
                this.wasm._lvglSetKeyboardGroup(groupObj);
            }
        }

        this.pageGroupWidgets.clear();

        for (const page of this.pages) {
            if (
                !this.project.settings.build.screensLifetimeSupport ||
                page.createAtStart
            ) {
                this.lvglCreate(page);
            }
        }

        // add widgets to groups
        for (const page of this.pages) {
            this.addGroupObjectsForPage(page);
        }

        this.reactionDispose = autorun(() => {
            const selectedPage = this.runtime.selectedPage;
            const pageState = this.pageStates.get(selectedPage)!;
            setObjects(selectedPage, this, pageState.activeObjects!);
            this.wasm._lvglScreenLoad(
                this.pages.indexOf(selectedPage),
                selectedPage._lvglObj!
            );
        });

        this.isMounted = true;
    }

    unmount() {
        if (this.reactionDispose) {
            this.reactionDispose();
        }

        for (const page of this.pages) {
            LVGLPageRuntime.detachRuntimeFromPage(page);
        }

        this.isMounted = false;
    }

    lvglCreateScreen(screenIndex: number) {
        const page = this.pages[screenIndex];

        const pageState = this.pageStates.get(page)!;
        if (!pageState.pageObj) {
            this.lvglCreate(page);
            this.addGroupObjectsForPage(page);
        }
    }

    lvglDeleteScreen(screenIndex: number) {
        const page = this.pages[screenIndex];
        const pageState = this.pageStates.get(page)!;
        if (pageState.pageObj) {
            this.changeColorCallbacks = this.changeColorCallbacks.filter(
                callback => callback.page != page
            );

            this.tickCallbacks = this.tickCallbacks.filter(
                tickCallback => tickCallback.page != page
            );

            this.eventHandlers = this.eventHandlers.filter(
                eventHandler => eventHandler.page != page
            );

            this.pageGroupWidgets.delete(page);
            this.wasm._lvglGroupRemoveObjectsForScreen(pageState.pageObj);

            this.wasm._lvglDeleteObject(pageState.pageObj);

            for (const widgetIndex of pageState.widgetIndexes) {
                this.wasm._lvglDeleteObjectIndex(widgetIndex);
            }

            this.wasm._lvglDeletePageFlowState(screenIndex);

            pageState.pageObj = 0;
        }
    }

    lvglCreate(page: Page) {
        this.page = page;

        runInAction(() => {
            this.page._lvglRuntime = this;
        });

        const pagePath = getObjectPathAsString(this.page);
        const pageIndex = this.runtime.assetsMap.flowIndexes[pagePath];

        const flowState = this.wasm._lvglGetFlowState(0, pageIndex);
        this.lvglCreateContext = {
            page: this.page,
            pageIndex,
            flowState
        };

        this.createStyles();

        this.widgetIndexes = [];

        const pageObj = this.page.lvglCreate(this, 0);

        for (const callback of this.postCreateCallbacks) {
            callback();
        }
        this.postCreateCallbacks = [];

        if (
            pageObj &&
            this.project.settings.build.screensLifetimeSupport &&
            this.page.deleteOnScreenUnload
        ) {
            this.wasm._lvglDeleteScreenOnUnload(pageIndex);
        }

        const pageState = this.pageStates.get(this.page)!;

        pageState.pageObj = pageObj;
        pageState.widgetIndexes = this.widgetIndexes;

        this.wasm._lvglAddScreenLoadedEventHandler(pageObj);

        runInAction(() => {
            this.page._lvglObj = pageObj;
        });

        this.pageStates.get(page)!.activeObjects = getObjects(page);

        return pageObj;
    }

    onNonActivePageViewRuntimeMounted(
        runtime: LVGLNonActivePageViewerRuntime,
        wasm: IWasmFlowRuntime,
        pageObj: number
    ) {
        const pageState = this.pageStates.get(runtime.page)!;
        if (pageState) {
            pageState.nonActivePageViewerRuntime = runtime;
            pageState.nonActivePageViewerRuntimeWasm = wasm;
            pageState.nonActivePageViewerRuntimePageObj = pageObj;
            pageState.nonActiveObjects = getObjects(runtime.page);
        }
    }

    onNonActivePageViewRuntimeUnmounted(
        runtime: LVGLNonActivePageViewerRuntime
    ) {
        const pageState = this.pageStates.get(runtime.page)!;
        if (pageState) {
            pageState.nonActivePageViewerRuntime = undefined;
            pageState.nonActiveObjects = undefined;
            if (pageState.activeObjects) {
                setObjects(pageState.page, this, pageState.activeObjects);
            }
        }
    }

    //

    addGroupObjectsForPage(page: Page) {
        if (!page._lvglObj) {
            return;
        }

        for (let i = 0; i < this.project.lvglGroups.groups.length; i++) {
            const group = this.project.lvglGroups.groups[i];

            const groupWidgets = this.pageGroupWidgets.get(page);

            if (groupWidgets) {
                let widgetsInGroup = groupWidgets.filter(
                    groupObject => groupObject.group == group.name
                );

                widgetsInGroup.sort((a, b) => {
                    let aIndex = a.groupIndex;
                    let bIndex = b.groupIndex;

                    if (aIndex <= 0) {
                        if (bIndex > 0) {
                            return 1;
                        }
                    } else if (bIndex <= 0) {
                        return -1;
                    }

                    if (aIndex == bIndex) {
                        aIndex = widgetsInGroup.indexOf(a);
                        bIndex = widgetsInGroup.indexOf(b);
                    }

                    return aIndex - bIndex;
                });

                for (const widgetInGroup of widgetsInGroup) {
                    this.wasm._lvglGroupAddObject(
                        page._lvglObj,
                        this.lvglGroupObjects[i],
                        widgetInGroup.obj
                    );
                }
            }
        }
    }

    //
    override beginUserWidget(widget: LVGLUserWidgetWidget) {
        this.userWidgetsStack.push(widget);
    }

    override get isInsideUserWidget() {
        return this.userWidgetsStack.length > 0;
    }

    override endUserWidget() {
        this.userWidgetsStack.pop();
    }

    override getWidgetIndex(object: LVGLWidget | Page) {
        const identifier = [
            ...this.userWidgetsStack.map(
                widget =>
                    widget.identifier ||
                    this.runtime.assetsMap.lvglWidgetGeneratedIdentifiers[
                        widget.objID
                    ]
            ),
            object instanceof ProjectEditor.LVGLWidgetClass
                ? object.identifier ||
                  this.runtime.assetsMap.lvglWidgetGeneratedIdentifiers[
                      object.objID
                  ]
                : object.name
        ]
            .map(identifier =>
                identifier
                    ? getName(
                          "",
                          identifier,
                          NamingConvention.UnderscoreLowerCase
                      )
                    : "?"
            )
            .join(USER_WIDGET_IDENTIFIER_SEPARATOR);

        const widgetIndex =
            this.runtime.assetsMap.lvglWidgetIndexes[identifier];
        if (widgetIndex != undefined) {
            return widgetIndex;
        }

        if (this.nextWidgetIndex == -1) {
            this.nextWidgetIndex = Math.max(
                ...Object.keys(this.runtime.assetsMap.lvglWidgetIndexes).map(
                    key => this.runtime.assetsMap.lvglWidgetIndexes[key]
                )
            );

            if (this.nextWidgetIndex == -Infinity) {
                this.nextWidgetIndex = 0;
            } else {
                this.nextWidgetIndex++;
            }
        }

        return this.nextWidgetIndex++;
    }

    getLvglObjectByName(
        objectName: string,
        userWidgetsStack: LVGLUserWidgetWidget[]
    ) {
        const identifier = [
            ...userWidgetsStack.map(
                widget =>
                    widget.identifier ||
                    this.runtime.assetsMap.lvglWidgetGeneratedIdentifiers[
                        widget.objID
                    ]
            ),
            objectName
        ]
            .map(identifier =>
                identifier
                    ? getName(
                          "",
                          identifier,
                          NamingConvention.UnderscoreLowerCase
                      )
                    : "?"
            )
            .join(USER_WIDGET_IDENTIFIER_SEPARATOR);
        
        return this.runtime.assetsMap.lvglWidgetIndexes[identifier];
    }

    getLvglObjectNameFromIndex(index: number) {
        for (const [name, idx] of Object.entries(
            this.runtime.assetsMap.lvglWidgetIndexes
        )) {
            if (idx == index) {
                return this.stringLiteral(name);
            }
        }

        return 0;
    }

    override addTickCallback(callback: (flowState: number) => void) {
        this.tickCallbacks.push({
            page: this.page,
            flowState: this.lvglCreateContext.flowState,
            callback
        });
    }

    lvglScreenTick() {
        let tickCount = 0;
        for (let tickCallback of this.tickCallbacks) {
            if (this.runtime.selectedPage == tickCallback.page) {
                tickCallback.callback(tickCallback.flowState);
                tickCount++;
            }
        }
        
    }

    override addEventHandler(
        obj: number,
        eventName: string,
        callback: (event: number) => void
    ) {
        const eventCode = getLvglEvents(this.project)[eventName].code;

        if (!this.eventHandlers.find(eventHandler => eventHandler.obj == obj)) {
            this.wasm._lvglAddEventHandler(obj);
        }

        this.eventHandlers.push({
            page: this.page,
            obj,
            eventCode,
            callback
        });
    }

    override lvglOnEventHandler(obj: number, eventCode: number, event: number) {
        for (const eventHandler of this.eventHandlers) {
            if (
                eventHandler.obj == obj &&
                eventHandler.eventCode == eventCode
            ) {
                eventHandler.callback(event);
            }
        }
    }
}

////////////////////////////////////////////////////////////////////////////////

export class LVGLStylesEditorRuntime extends LVGLPageRuntime {
    static PREVIEW_WIDTH = 400;
    static PREVIEW_HEIGHT = 400;
    lvglWidgetsMap = new Map<string, LVGLWidget>();
    selectedStyle: LVGLStyle | undefined;
    autorRunDispose: IReactionDisposer | undefined;
    requestAnimationFrameId: number | undefined;
    canvas: HTMLCanvasElement | null = null;

    constructor(project: Project) {
        const widgets = getClassesDerivedFrom(
            project._store,
            ProjectEditor.LVGLWidgetClass
        ).filter(componentClass =>
            componentClass.objectClass.classInfo.enabledInComponentPalette
                ? componentClass.objectClass.classInfo.enabledInComponentPalette(
                      ProjectType.LVGL,
                      project._store
                  )
                : true
        );

        const page = createObject<Page>(
            project._store,
            {
                components: widgets.map(componentClass =>
                    Object.assign(
                        {},
                        getDefaultValue(
                            project._store,
                            componentClass.objectClass.classInfo
                        ),
                        {
                            type: componentClass.name,
                            left: 0,
                            leftUnit: "px",
                            top: 0,
                            topUnit: "px"
                        }
                    )
                )
            },
            ProjectEditor.PageClass,
            undefined,
            true
        );

        setParent(page, project);

        super(page);

        const lvglScreenWidget = page.lvglScreenWidget!;

        lvglScreenWidget.localStyles.definition =
            lvglScreenWidget.localStyles.addPropertyToDefinition(
                pad_top_property_info,
                "MAIN",
                "DEFAULT",
                10
            );
        lvglScreenWidget.localStyles.definition =
            lvglScreenWidget.localStyles.addPropertyToDefinition(
                pad_bottom_property_info,
                "MAIN",
                "DEFAULT",
                10
            );
        lvglScreenWidget.localStyles.definition =
            lvglScreenWidget.localStyles.addPropertyToDefinition(
                pad_left_property_info,
                "MAIN",
                "DEFAULT",
                10
            );
        lvglScreenWidget.localStyles.definition =
            lvglScreenWidget.localStyles.addPropertyToDefinition(
                pad_right_property_info,
                "MAIN",
                "DEFAULT",
                10
            );

        this.lvglWidgetsMap.set(lvglScreenWidget.type, lvglScreenWidget);

        for (const component of lvglScreenWidget.children) {
            this.lvglWidgetsMap.set(component.type, component);
        }

        makeObservable(this, {
            selectedStyle: observable,
            setSelectedStyle: action
        });

        this.mount();
    }

    get isEditor() {
        return true;
    }

    get displayWidth() {
        return LVGLStylesEditorRuntime.PREVIEW_WIDTH;
    }

    get displayHeight() {
        return LVGLStylesEditorRuntime.PREVIEW_HEIGHT;
    }

    mount() {
        if (this.isMounted) {
            return;
        }

        const wasm = getLvglWasmFlowRuntimeConstructor(this.lvglVersion)(
            async () => {
                if (this.wasm != wasm) {
                    return;
                }

                runInAction(() => {
                    this.page._lvglRuntime = this;
                    this.page._lvglObj = undefined;
                });

                this.wasm._init(
                    0,
                    0,
                    0,
                    0,
                    this.displayWidth,
                    this.displayHeight,
                    this.project.settings.general.darkTheme,
                    -(new Date().getTimezoneOffset() / 60) * 100,
                    false
                );

                // lv_bin_decoder_init() for LVGL 9.2 binary image decoding
                if (typeof this.wasm._lv_bin_decoder_init === "function") {
                    this.wasm._lv_bin_decoder_init();
                }

                this.requestAnimationFrameId = window.requestAnimationFrame(
                    this.tick
                );

                this.autorRunDispose = autorun(() => {
                    if (!this.isMounted) {
                        return;
                    }

                    // set all _lvglObj to undefined
                    runInAction(() => {
                        this.page._lvglWidgets.forEach(
                            widget => (widget._lvglObj = undefined)
                        );
                    });

                    this.freeAllButtonMatrixBuffers();

                    this.selectedStyle;
                    this.project._store.uiStateStore.lvglState;

                    // set all flags to HIDDEN, except selected widget
                    // also, set _useStyleForStylePreview
                    runInAction(() => {
                        for (const lvglWidget of this.lvglWidgetsMap.values()) {
                            const flags =
                                lvglWidget.widgetFlags.trim() != ""
                                    ? lvglWidget.widgetFlags.split("|")
                                    : [];

                            const i = flags.indexOf("HIDDEN");
                            if (i != -1) {
                                flags.splice(i, 1);
                            }

                            if (
                                this.selectedStyle &&
                                this.canvas &&
                                lvglWidget.type ==
                                    this.selectedStyle.forWidgetType
                            ) {
                                lvglWidget._useStyleForStylePreview =
                                    this.selectedStyle.name;

                                // "DEFAULT",
                                // "CHECKED",
                                // "PRESSED",
                                // "CHECKED|PRESSED",
                                // "DISABLED",
                                // "FOCUSED"
                                lvglWidget.states =
                                    this.project._store.uiStateStore.lvglState;
                            } else {
                                lvglWidget._useStyleForStylePreview = "";
                                lvglWidget.states = "";

                                if (lvglWidget != this.page.lvglScreenWidget) {
                                    flags.push("HIDDEN");
                                }
                            }

                            lvglWidget.widgetFlags = flags.join("|");
                        }
                    });

                    // Delete the old page object BEFORE creating/loading the new one
                    const oldPageObj = this.page._lvglObj;
                    if (oldPageObj != undefined) {
                        this.wasm._lvglDeleteObject(oldPageObj);
                        runInAction(() => {
                            this.page._lvglObj = undefined;
                        });
                    }

                    const pageObj = this.page.lvglCreate(this, 0);
                    if (pageObj == null) {
                        console.error("pageObj is null/undefined");
                        return;
                    }

                    this.wasm._lvglScreenLoad(-1, pageObj);

                    runInAction(() => {
                        this.page._lvglObj = pageObj;
                    });
                });
            }
        );

        this.wasm = wasm;
        this.isMounted = true;
    }

    tick = () => {
        if (this.canvas) {
            this.wasm._mainLoop();

            var buf_addr = this.wasm._getSyncedBuffer();
            if (buf_addr != 0) {
                const screen = new Uint8ClampedArray(
                    this.wasm.HEAPU8.subarray(
                        buf_addr,
                        buf_addr + this.displayWidth * this.displayHeight * 4
                    )
                );

                var imgData = new ImageData(
                    screen,
                    this.displayWidth,
                    this.displayHeight
                );

                const ctx = this.canvas.getContext("2d");

                if (ctx) {
                    ctx.putImageData(
                        imgData,
                        0,
                        0,
                        0,
                        0,
                        this.displayWidth,
                        this.displayHeight
                    );
                }
            }
        }

        this.requestAnimationFrameId = window.requestAnimationFrame(this.tick);
    };

    unmount() {
        if (!this.isMounted) {
            return;
        }

        if (this.requestAnimationFrameId) {
            window.cancelAnimationFrame(this.requestAnimationFrameId);
            this.requestAnimationFrameId = undefined;
        }

        if (this.autorRunDispose) {
            this.autorRunDispose();
            this.autorRunDispose = undefined;
        }

        LVGLPageRuntime.detachRuntimeFromPage(this.page);

        this.isMounted = false;
    }

    getLvglObj(lvglStyle: LVGLStyle) {
        const lvglWidget = this.lvglWidgetsMap.get(lvglStyle.forWidgetType);
        return lvglWidget ? lvglWidget._lvglObj : 0;
    }

    setSelectedStyle(
        selectedStyle: LVGLStyle | undefined,
        canvas: HTMLCanvasElement | null
    ) {
        this.selectedStyle = selectedStyle;
        this.canvas = canvas;
    }
}

////////////////////////////////////////////////////////////////////////////////

function getObjects(page: Page) {
    const objects = [];
    objects.push(page._lvglObj!);

    page._lvglWidgets.forEach(widget => objects.push(widget._lvglObj!));

    return objects;
}

function setObjects(
    page: Page,
    lvglRuntime: LVGLPageRuntime,
    objects: number[]
) {
    let index = 0;

    runInAction(() => {
        page._lvglRuntime = lvglRuntime;

        page._lvglObj = objects[index++];

        page._lvglWidgets.forEach(
            widget => (widget._lvglObj = objects[index++])
        );
    });
}
