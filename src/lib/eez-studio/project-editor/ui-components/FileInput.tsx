import React from "react";
import { dialog, getCurrentWindow } from "@electron/remote";

import { Icon } from "eez-studio-ui/icon";
import { FieldComponent } from "eez-studio-ui/generic-dialog";
import { ProjectContext } from "project-editor/project/context";
import {
    BITMAP_SIZE_OPTIONS,
    DEFAULT_BITMAP_SIZE_PX,
    ICON_SET_FOOTPRINT_KB,
    MAX_BITMAP_SIZE_PX,
    MAX_ORIGINAL_IMAGE_BYTES,
    bitmapFootprintKb,
    formatBytes,
    isOriginalAllowed,
    loadImageElement,
    shrinkDataUrlToFit
} from "project-editor/ui-components/image-size";

////////////////////////////////////////////////////////////////////////////////

export class RelativeFileInput extends FieldComponent {
    static contextType = ProjectContext;
    declare context: React.ContextType<typeof ProjectContext>;

    onClear = () => {
        this.props.onChange(undefined);
    };

    onSelect = async () => {
        const result = await dialog.showOpenDialog(getCurrentWindow(), {
            properties: ["openFile"],
            filters: this.props.fieldProperties.options.filters,
            defaultPath: this.context.uiStateStore.openDialogDefaultPath || this.context.filePath
        });

        if (result.filePaths && result.filePaths[0]) {
            this.context.uiStateStore.openDialogDefaultPath = result.filePaths[0];
            this.props.onChange(
                this.context.getFilePathRelativeToProjectPath(
                    result.filePaths[0]
                )
            );
        }
    };

    render() {
        let clearButton: JSX.Element | undefined;

        if (this.props.values[this.props.fieldProperties.name]) {
            clearButton = (
                <button
                    className="btn btn-default"
                    type="button"
                    onClick={this.onClear}
                >
                    <Icon icon="material:close" size={17} />
                </button>
            );
        }

        return (
            <div className="input-group">
                <input
                    type="text"
                    className="form-control"
                    value={
                        this.props.values[this.props.fieldProperties.name] || ""
                    }
                    readOnly
                />
                <>
                    {clearButton}
                    <button
                        className="btn btn-secondary"
                        type="button"
                        onClick={this.onSelect}
                    >
                        &hellip;
                    </button>
                </>
            </div>
        );
    }
}

////////////////////////////////////////////////////////////////////////////////

export class AbsoluteFileInput extends FieldComponent {
    static contextType = ProjectContext;
    declare context: React.ContextType<typeof ProjectContext>;

    onClear = () => {
        this.props.onChange(undefined);
    };

    onSelect = async () => {
        const result = await dialog.showOpenDialog(getCurrentWindow(), {
            properties: ["openFile"],
            filters: this.props.fieldProperties.options.filters,
            defaultPath: this.context.uiStateStore.openDialogDefaultPath || this.context.filePath
        });

        if (result.filePaths && result.filePaths[0]) {
            this.context.uiStateStore.openDialogDefaultPath = result.filePaths[0];
            this.props.onChange(result.filePaths[0]);
        }
    };

    render() {
        let clearButton: JSX.Element | undefined;

        if (this.props.values[this.props.fieldProperties.name]) {
            clearButton = (
                <button
                    className="btn btn-default"
                    type="button"
                    onClick={this.onClear}
                >
                    <Icon icon="material:close" size={17} />
                </button>
            );
        }

        return (
            <div className="input-group">
                <input
                    type="text"
                    className="form-control"
                    value={
                        this.props.values[this.props.fieldProperties.name] || ""
                    }
                    readOnly
                />
                <>
                    {clearButton}
                    <button
                        className="btn btn-secondary"
                        type="button"
                        onClick={this.onSelect}
                    >
                        &hellip;
                    </button>
                </>
            </div>
        );
    }
}

////////////////////////////////////////////////////////////////////////////////

export class MultipleAbsoluteFileInput extends FieldComponent {
    static contextType = ProjectContext;
    declare context: React.ContextType<typeof ProjectContext>;

    onClear = () => {
        this.props.onChange(undefined);
    };

    /**
     * The web build ships no Electron: `@electron/remote` is aliased to
     * `t3-eez-bridge/stubs/electron-kitchen.ts`, whose `showOpenDialog` resolves
     * `{ filePaths: [], canceled: false }` without opening anything — which is why the "…" button in
     * the New Bitmap dialog did nothing. That exact signature (not cancelled, zero paths) is the
     * fallback signal, and the browser's own picker takes over.
     *
     * It hands back `data:` URLs rather than paths: a file on the user's PC has no path the project's
     * `fs` could read, and `createBitmap()` takes that form as an embedded image.
     */
    pickFilesInBrowser() {
        const input = document.createElement("input");
        input.type = "file";
        input.multiple = true;
        input.accept = "image/png,image/jpeg,.png,.jpg,.jpeg";
        input.onchange = async () => {
            const files = Array.from(input.files || []);
            if (!files.length) {
                return;
            }
            const read = (file: File) =>
                new Promise<string>((resolve, reject) => {
                    const reader = new FileReader();
                    reader.onload = () => resolve(String(reader.result));
                    reader.onerror = () => reject(reader.error);
                    reader.readAsDataURL(file);
                });
            try {
                this.props.onChange(await Promise.all(files.map(read)));
            } catch (e) {
                console.error("Could not read the selected file(s).", e);
            }
        };
        input.click();
    }

    onSelect = async () => {
        let result: any;
        try {
            result = await dialog.showOpenDialog(getCurrentWindow(), {
                properties: ["openFile", "multiSelections"],
                filters: this.props.fieldProperties.options.filters,
                defaultPath: this.context.uiStateStore.openDialogDefaultPath || this.context.filePath
            });
        } catch (e) {
            result = undefined;
        }

        if (result && result.canceled) {
            return;
        }

        const filePaths: string[] | undefined = result && result.filePaths;
        if (!filePaths || filePaths.length === 0) {
            this.pickFilesInBrowser();
            return;
        }

        this.context.uiStateStore.openDialogDefaultPath = filePaths[0];
        this.props.onChange(filePaths);
    };

    get value() {
        const value = this.props.values[this.props.fieldProperties.name];
        if (!value) {
            return "";
        }

        if (value.length > 1) {
            return `${value.length} images selected`;
        }

        const single = value[0];
        return typeof single === "string" && single.startsWith("data:")
            ? "<selected image>"
            : single;
    }

    render() {
        let clearButton: JSX.Element | undefined;

        if (this.props.values[this.props.fieldProperties.name]) {
            clearButton = (
                <button
                    className="btn btn-default"
                    type="button"
                    onClick={this.onClear}
                >
                    <Icon icon="material:close" size={17} />
                </button>
            );
        }

        return (
            <div className="input-group">
                <input
                    type="text"
                    className="form-control"
                    value={this.value}
                    readOnly
                />
                <>
                    {clearButton}
                    <button
                        className="btn btn-secondary"
                        type="button"
                        onClick={this.onSelect}
                    >
                        &hellip;
                    </button>
                </>
            </div>
        );
    }
}

////////////////////////////////////////////////////////////////////////////////

interface PickedImage {
    dataUrl: string;
    fileName: string;
    width: number;
    height: number;
    /** File size as picked, the number the 5 KB "Original" limit is measured against. */
    bytes: number;
}

interface SizedImage {
    dataUrl: string;
    width: number;
    height: number;
}

/** `16×16, 32×32 or 64×64` — built from the same presets the buttons use, so the advice can't drift. */
const SIZE_CHOICES = (() => {
    const labels = BITMAP_SIZE_OPTIONS.map(px => `${px}×${px}`);
    return `${labels.slice(0, -1).join(", ")} or ${labels[labels.length - 1]}`;
})();

/**
 * The New Bitmap dialog's Image row.
 *
 * A plain "…" file input is not enough here, because the choice being made is not *which* file but *how
 * big* it will be on the panel: the firmware turns every bitmap into a C array, so a 512×512 upload
 * costs ≈ 1 MB of flash where the whole 16-icon set of a T3-TSTAT11 costs ≈ 80 KB. This field therefore
 * shows the real file name, a preview of what will actually be stored, the size buttons, and the
 * footprint in KB.
 *
 * The value it hands to the dialog is already final (shrunk), so the caller stores it as is.
 */
export class BitmapImageField extends FieldComponent {
    state: {
        images: PickedImage[];
        sizePx: number | "original";
        results: SizedImage[];
        busy: boolean;
    } = {
        images: [],
        sizePx: DEFAULT_BITMAP_SIZE_PX,
        results: [],
        busy: false
    };

    /**
     * Flash the picked images would cost at their natural size — the reason "Original" is limited. The
     * panel cannot scale a bitmap afterwards, so this is what would really be stored.
     */
    get naturalFootprintKb() {
        return this.state.images.reduce(
            (sum, image) =>
                sum + bitmapFootprintKb(image.width, image.height),
            0
        );
    }

    /**
     * The single ⓘ line under the size buttons.
     *
     * It always ends with the action, because a diagnosis without a next step ("over the limit") is what
     * leaves people hovering a greyed-out segment. The stored cost is not repeated for presets: the
     * preview above already writes it under the image.
     */
    get note(): { text: string; warning: boolean } {
        const blocked = this.blockedOriginal;

        if (!blocked.length) {
            return {
                warning: false,
                text: `The panel stores every bitmap in its own flash and RAM. Its 16 icons are 19–60 px and take ≈ ${ICON_SET_FOOTPRINT_KB} KB together, so the normal range for an icon is ${SIZE_CHOICES}.`
            };
        }

        const limit = `${MAX_BITMAP_SIZE_PX} px / ${formatBytes(
            MAX_ORIGINAL_IMAGE_BYTES
        )}`;

        if (this.state.images.length > 1) {
            const overCount = blocked.length;
            const total = this.state.images.length;
            return {
                warning: true,
                text: `Original is off — ${overCount} of ${total} images ${
                    overCount === 1 ? "is" : "are"
                } over the ${limit} limit. Please shrink them to ${SIZE_CHOICES}.`
            };
        }

        const image = blocked[0];
        const over: string[] = [];
        if (Math.max(image.width, image.height) > MAX_BITMAP_SIZE_PX) {
            over.push(`${image.width}×${image.height} px`);
        }
        if (image.bytes > MAX_ORIGINAL_IMAGE_BYTES) {
            over.push(formatBytes(image.bytes));
        }
        const kb = this.naturalFootprintKb;

        return {
            warning: true,
            text: `Original is off — this image is ${over.join(
                " / "
            )}, over the ${limit} limit${
                kb ? ` (≈ ${kb} KB of flash as is)` : ""
            }. Please shrink it to ${SIZE_CHOICES}.`
        };
    }

    /**
     * "Original" is a dead end for anything that is not already icon-sized: the panel cannot scale a
     * bitmap afterwards, so keeping a 512×512 photo as is would cost ≈ 1 MB of flash. Blocked on either
     * limit — pixels or file size.
     */
    get blockedOriginal() {
        return this.state.images.filter(image => !isOriginalAllowed(image));
    }

    clear = () => {
        this.setState({ images: [], results: [] });
        this.props.onChange(undefined);
    };

    /**
     * The web build ships no Electron file dialog (`@electron/remote` is aliased to a stub returning
     * zero paths), so the browser's own picker is the one that works; it hands back `data:` URLs, which
     * is also how bitmaps are stored in a project anyway.
     */
    pick = () => {
        const input = document.createElement("input");
        input.type = "file";
        input.multiple = true;
        input.accept = "image/png,image/jpeg,.png,.jpg,.jpeg";
        input.onchange = async () => {
            const files = Array.from(input.files || []);
            if (!files.length) {
                return;
            }
            try {
                const images = await Promise.all(files.map(readPickedImage));
                // A larger image may arrive while "Original" is selected: fall back rather than store it.
                const sizePx =
                    this.state.sizePx === "original" &&
                    images.some(image => !isOriginalAllowed(image))
                        ? DEFAULT_BITMAP_SIZE_PX
                        : this.state.sizePx;
                const results = await this.buildResults(images, sizePx);
                this.autoFillName(images[0].fileName);
                this.setState({ images, results, sizePx });
                this.props.onChange(results.map(result => result.dataUrl));
            } catch (e) {
                console.error("Could not read the selected image(s).", e);
            }
        };
        input.click();
    };

    /**
     * Fill in `Name` from the file name, but only while the user has not typed one — the dialog's values
     * are observable, so writing here updates the Name row immediately.
     */
    autoFillName = (fileName: string) => {
        const values = this.props.values;
        if (values.name) {
            return;
        }
        const base = fileName
            .replace(/\.[^.]+$/, "")
            .replace(/[^\w\- ]+/g, "_")
            .trim();
        if (base) {
            values.name = base;
        }
    };

    /**
     * Always re-shrink from the original bytes, never from an earlier result, so going 64 → 16 → 64 does
     * not degrade the image step by step.
     */
    buildResults = async (
        images: PickedImage[],
        sizePx: number | "original"
    ): Promise<SizedImage[]> => {
        const results: SizedImage[] = [];
        for (const image of images) {
            if (sizePx === "original") {
                results.push({
                    dataUrl: image.dataUrl,
                    width: image.width,
                    height: image.height
                });
                continue;
            }
            const shrunk = await shrinkDataUrlToFit(image.dataUrl, sizePx);
            results.push(
                shrunk
                    ? {
                          dataUrl: shrunk.dataUrl,
                          width: shrunk.to.width,
                          height: shrunk.to.height
                      }
                    : {
                          dataUrl: image.dataUrl,
                          width: image.width,
                          height: image.height
                      }
            );
        }
        return results;
    };

    applySize = async (sizePx: number | "original") => {
        if (sizePx === "original" && this.blockedOriginal.length) {
            return;
        }
        if (!this.state.images.length) {
            this.setState({ sizePx });
            return;
        }
        this.setState({ sizePx, busy: true });
        const results = await this.buildResults(this.state.images, sizePx);
        this.setState({ results, busy: false });
        this.props.onChange(results.map(result => result.dataUrl));
    };

    get fileLabel() {
        const { images } = this.state;
        if (!images.length) {
            return "";
        }
        if (images.length === 1) {
            return images[0].fileName;
        }
        return `${images.length} images (${images[0].fileName} …)`;
    }

    render() {
        const { images, results, sizePx, busy } = this.state;

        const totalKb = results.reduce(
            (sum, result) =>
                sum + bitmapFootprintKb(result.width, result.height),
            0
        );
        const note = this.note;

        return (
            <div className="bitmap-image-field">
                <div className="input-group">
                    <input
                        type="text"
                        className="form-control"
                        value={this.fileLabel}
                        placeholder="No image selected"
                        title={this.fileLabel}
                        readOnly
                    />
                    {images.length > 0 && (
                        <button
                            className="btn btn-default"
                            type="button"
                            title="Clear"
                            onClick={this.clear}
                        >
                            <Icon icon="material:close" size={17} />
                        </button>
                    )}
                    <button
                        className="btn btn-secondary"
                        type="button"
                        title="Choose an image"
                        onClick={this.pick}
                    >
                        <Icon icon="material:folder_open" size={17} />
                    </button>
                </div>

                {results.length > 0 && (
                    <div style={PREVIEW_BOX_STYLE}>
                        <img
                            src={results[0].dataUrl}
                            alt=""
                            style={PREVIEW_IMAGE_STYLE}
                        />
                        <div style={PREVIEW_CAPTION_STYLE}>
                            {images.length === 1 && (
                                <div>
                                    {images[0].width}×{images[0].height} px
                                    {" · "}
                                    {formatBytes(images[0].bytes)}
                                    <span style={{ opacity: 0.6 }}>
                                        {" → "}
                                    </span>
                                    <strong>
                                        {results[0].width}×{results[0].height}
                                    </strong>{" "}
                                    px
                                </div>
                            )}
                            <div style={{ opacity: 0.75 }}>
                                ≈ {totalKb} KB of panel flash
                                {images.length > 1
                                    ? ` (${images.length} images)`
                                    : ""}
                            </div>
                        </div>
                        {busy && (
                            <div style={PREVIEW_CAPTION_STYLE}>Working…</div>
                        )}
                    </div>
                )}

                <div
                    className="bitmap-size-seg"
                    role="group"
                    aria-label="Bitmap size"
                >
                    {BITMAP_SIZE_OPTIONS.map(px => (
                        <button
                            key={px}
                            type="button"
                            aria-pressed={sizePx === px}
                            title={`Shrink to ${px} × ${px} px`}
                            onClick={() => this.applySize(px)}
                        >
                            {px}×{px}
                        </button>
                    ))}
                    <button
                        type="button"
                        aria-pressed={sizePx === "original"}
                        disabled={note.warning}
                        title={
                            note.warning
                                ? note.text
                                : "Keep the image at the size it was picked at"
                        }
                        onClick={() => this.applySize("original")}
                    >
                        Original
                    </button>
                </div>

                <div style={note.warning ? INFO_WARN_STYLE : INFO_STYLE}>
                    <Icon icon="material:info_outline" size={16} />
                    <span>{note.text}</span>
                </div>
            </div>
        );
    }
}

const PREVIEW_BOX_STYLE: React.CSSProperties = {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    gap: 10,
    marginTop: 8,
    padding: 8,
    borderRadius: 4,
    border: "1px solid rgba(127, 127, 127, 0.35)",
    background:
        "repeating-conic-gradient(rgba(127,127,127,0.12) 0% 25%, transparent 0% 50%) 50% / 12px 12px"
};

const PREVIEW_IMAGE_STYLE: React.CSSProperties = {
    maxWidth: 64,
    maxHeight: 64,
    imageRendering: "pixelated",
    background: "transparent"
};

const PREVIEW_CAPTION_STYLE: React.CSSProperties = {
    fontSize: 12,
    lineHeight: 1.5
};

const INFO_STYLE: React.CSSProperties = {
    display: "flex",
    alignItems: "flex-start",
    gap: 6,
    marginTop: 8,
    fontSize: 12,
    lineHeight: 1.5,
    opacity: 0.75
};

const INFO_WARN_STYLE: React.CSSProperties = {
    ...INFO_STYLE,
    opacity: 1,
    color: "#b8860b"
};

function readPickedImage(file: File): Promise<PickedImage> {
    return new Promise<PickedImage>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = async () => {
            const dataUrl = String(reader.result);
            let width = 0;
            let height = 0;
            try {
                const image = await loadImageElement(dataUrl);
                width = image.naturalWidth;
                height = image.naturalHeight;
            } catch {
                // undecodable: keep the bytes, the preview will simply be empty
            }
            resolve({
                dataUrl,
                fileName: file.name,
                width,
                height,
                bytes: file.size
            });
        };
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
    });
}

////////////////////////////////////////////////////////////////////////////////

export class AbsoluteFileSaveInput extends FieldComponent {
    static contextType = ProjectContext;
    declare context: React.ContextType<typeof ProjectContext>;

    onClear = () => {
        this.props.onChange(undefined);
    };

    onSelect = async () => {
        const result = await dialog.showSaveDialog(getCurrentWindow(), {
            properties: ["showOverwriteConfirmation"],
            filters: this.props.fieldProperties.options.filters,
            defaultPath: this.context.uiStateStore.openDialogDefaultPath || this.context.filePath
        });

        if (result.filePath) {
            this.context.uiStateStore.openDialogDefaultPath = result.filePath;
            this.props.onChange(result.filePath);
        }
    };

    render() {
        let clearButton: JSX.Element | undefined;

        if (this.props.values[this.props.fieldProperties.name]) {
            clearButton = (
                <button
                    className="btn btn-default"
                    type="button"
                    onClick={this.onClear}
                >
                    <Icon icon="material:close" size={17} />
                </button>
            );
        }

        return (
            <div className="input-group">
                <input
                    type="text"
                    className="form-control"
                    value={
                        this.props.values[this.props.fieldProperties.name] || ""
                    }
                    readOnly
                />
                <>
                    {clearButton}
                    <button
                        className="btn btn-secondary"
                        type="button"
                        onClick={this.onSelect}
                    >
                        &hellip;
                    </button>
                </>
            </div>
        );
    }
}
