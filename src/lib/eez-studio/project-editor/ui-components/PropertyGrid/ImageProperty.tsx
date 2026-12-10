import fs from "fs";
import { clipboard, getCurrentWindow, nativeImage } from "@electron/remote";
import React from "react";
import { observer } from "mobx-react";
import { makeObservable, observable, runInAction } from "mobx";
import { dialog } from "@electron/remote";
import { pathToFileURL } from "url";

import * as notification from "eez-studio-ui/notification";

import type { PropertyProps } from "project-editor/core/object";
import { ProjectContext } from "project-editor/project/context";
import {
    MAX_BITMAP_FILE_BYTES,
    exceedsPushBudget,
    oversizeEncodedMessage,
    oversizeFileMessage
} from "project-editor/ui-components/image-size";
import { Icon } from "eez-studio-ui/icon";

export const ImageProperty = observer(
    class ImageProperty extends React.Component<
        PropertyProps & { value: any; changeValue: (newValue: any) => void }
    > {
        static contextType = ProjectContext;
        declare context: React.ContextType<typeof ProjectContext>;

        constructor(props: any) {
            super(props);

            makeObservable(this, {
                hasClipboardImage: observable,
                imageSize: observable
            });
        }

        interval: any;
        hasClipboardImage: boolean;
        /** Natural size of the embedded image, once it has decoded. */
        imageSize: { width: number; height: number } | undefined;
        /** The value `imageSize` describes, so a replacement is measured once. */
        private imageSizeFor: string | undefined;

        /**
         * Measure an embedded image so the field can say `PNG 480×320` instead of "<embedded image>".
         * Decoding is asynchronous, hence a stored size rather than a read during render.
         */
        measureImage = (value: string) => {
            if (!value.startsWith("data:image")) {
                this.imageSize = undefined;
                this.imageSizeFor = undefined;
                return;
            }
            if (this.imageSizeFor === value) {
                return;
            }
            this.imageSizeFor = value;
            const image = new Image();
            image.onload = () =>
                runInAction(() => {
                    this.imageSize = {
                        width: image.naturalWidth,
                        height: image.naturalHeight
                    };
                });
            image.src = value;
        };

        /**
         * The web build has no OS file dialog — `@electron/remote` is aliased to
         * `t3-eez-bridge/stubs/electron-kitchen.ts`, whose `showOpenDialog` resolves with an empty
         * `filePaths`, so the "…" button used to do nothing at all. Pick the file with the browser's
         * own `<input type="file">` and store it the way this project already stores every bitmap:
         * embedded as `data:image/png;base64,…`.
         *
         * PNG only: the LVGL build decodes bitmaps with pngjs, which reads PNG and nothing else.
         */
        pickImageInBrowser(changeValue: (newValue: any) => void) {
            const input = document.createElement("input");
            input.type = "file";
            input.accept = "image/png,.png";
            input.onchange = () => {
                const file = input.files && input.files[0];
                if (!file) {
                    return;
                }
                if (file.type !== "image/png" && !/\.png$/i.test(file.name)) {
                    notification.error(
                        "Pick a PNG file — the LVGL build converts PNG images only."
                    );
                    return;
                }
                if (file.size > MAX_BITMAP_FILE_BYTES) {
                    notification.error(
                        oversizeFileMessage(file.name, file.size)
                    );
                    return;
                }
                const reader = new FileReader();
                reader.onload = () => {
                    const dataUrl = String(reader.result);
                    /* One push body is capped at 512 KB by the panel — see image-size.ts. */
                    if (exceedsPushBudget(dataUrl)) {
                        notification.error(
                            oversizeEncodedMessage(file.name, dataUrl)
                        );
                        return;
                    }
                    changeValue(dataUrl);
                };
                reader.onerror = () =>
                    notification.error("Could not read that file.");
                reader.readAsDataURL(file);
            };
            input.click();
        }

        componentDidMount(): void {
            this.measureImage(this.props.value || "");
            this.interval = setInterval(() => {
                runInAction(() => {
                    this.hasClipboardImage =
                        clipboard
                            .availableFormats()
                            .find(format => format.indexOf("image/") != -1) !=
                        undefined;
                });
            }, 100);
        }

        componentDidUpdate(): void {
            this.measureImage(this.props.value || "");
        }

        componentWillUnmount(): void {
            clearInterval(this.interval);
        }

        render() {
            const { propertyInfo, readOnly, value, changeValue } = this.props;

            const imageValue = value || "";
            const embeddedImage = imageValue.startsWith("data:image");
            const embeddedLabel = embeddedImage
                ? this.imageSize
                    ? `PNG ${this.imageSize.width}×${this.imageSize.height}`
                    : "embedded PNG"
                : imageValue;

            return (
                <div style={{ width: "100%" }}>
                    <div className="input-group">
                        {embeddedImage && (
                            <img
                                src={imageValue}
                                alt=""
                                title={embeddedLabel}
                                style={{
                                    width: 26,
                                    height: 26,
                                    marginRight: 6,
                                    objectFit: "contain",
                                    border: "1px solid var(--bs-border-color)",
                                    borderRadius: 3,
                                    background:
                                        "repeating-conic-gradient(rgba(127,127,127,0.15) 0% 25%, transparent 0% 50%) 50% / 8px 8px"
                                }}
                            />
                        )}
                        <input
                            type="text"
                            className="form-control"
                            value={embeddedLabel}
                            readOnly
                        />
                        {embeddedImage && (
                            <button
                                className="btn btn-secondary"
                                type="button"
                                onClick={() => {
                                    clipboard.writeImage(
                                        nativeImage.createFromDataURL(
                                            imageValue
                                        )
                                    );
                                    notification.info(
                                        "Image copied to clipboard"
                                    );
                                }}
                                title="Copy image to clipboard"
                            >
                                <Icon icon="material:content_copy" size={16} />
                            </button>
                        )}
                        {this.hasClipboardImage && (
                            <button
                                className="btn btn-secondary"
                                type="button"
                                onClick={() => {
                                    const pasted = clipboard
                                        .readImage()
                                        .toDataURL();
                                    if (exceedsPushBudget(pasted)) {
                                        notification.error(
                                            oversizeEncodedMessage(
                                                "The clipboard image",
                                                pasted
                                            )
                                        );
                                        return;
                                    }
                                    changeValue(pasted);
                                }}
                                title="Paste image from clipboard"
                            >
                                <Icon icon="material:content_paste" size={16} />
                            </button>
                        )}
                        {!readOnly && (
                            <button
                                className="btn btn-secondary"
                                type="button"
                                onClick={async () => {
                                    const result = await dialog.showOpenDialog(
                                        getCurrentWindow(),
                                        {
                                            properties: ["openFile"],
                                            filters: [
                                                {
                                                    name: "Image files",
                                                    extensions: [
                                                        "png",
                                                        "jpg",
                                                        "jpeg"
                                                    ]
                                                },
                                                {
                                                    name: "All Files",
                                                    extensions: ["*"]
                                                }
                                            ],
                                            defaultPath: this.context.uiStateStore.openDialogDefaultPath || this.context.filePath
                                        }
                                    );
                                    const filePaths = result.filePaths;
                                    if (
                                        !result.canceled &&
                                        (!filePaths || filePaths.length === 0)
                                    ) {
                                        /* No OS dialog in this build — see pickImageInBrowser. */
                                        this.pickImageInBrowser(changeValue);
                                        return;
                                    }
                                    if (filePaths && filePaths[0]) {
                                        this.context.uiStateStore.openDialogDefaultPath = result.filePaths[0];

                                        const embeddedImage =
                                            propertyInfo.embeddedImage != undefined
                                                ? typeof propertyInfo.embeddedImage == "boolean"
                                                    ? propertyInfo.embeddedImage
                                                    : propertyInfo.embeddedImage(
                                                          this.props.objects[0]
                                                      )
                                                : false;
                                        if (embeddedImage) {
                                            fs.readFile(
                                                this.context.getAbsoluteFilePath(
                                                    filePaths[0]
                                                ),
                                                "base64",
                                                (err: any, data: any) => {
                                                    if (err) {
                                                        return;
                                                    }
                                                    const dataUrl =
                                                        "data:image/png;base64," +
                                                        data;
                                                    if (
                                                        exceedsPushBudget(
                                                            dataUrl
                                                        )
                                                    ) {
                                                        notification.error(
                                                            oversizeEncodedMessage(
                                                                filePaths[0],
                                                                dataUrl
                                                            )
                                                        );
                                                        return;
                                                    }
                                                    changeValue(dataUrl);
                                                }
                                            );
                                        } else {
                                            /* Referenced by path, but the bytes still travel in a 512 KB body. */
                                            try {
                                                const bytes = fs.statSync(
                                                    this.context.getAbsoluteFilePath(
                                                        filePaths[0]
                                                    )
                                                ).size;
                                                if (
                                                    bytes >
                                                    MAX_BITMAP_FILE_BYTES
                                                ) {
                                                    notification.error(
                                                        oversizeFileMessage(
                                                            filePaths[0],
                                                            bytes
                                                        )
                                                    );
                                                    return;
                                                }
                                            } catch {
                                                /* unreadable here — the project checker reports it */
                                            }
                                            changeValue(
                                                this.context.getFilePathRelativeToProjectPath(
                                                    filePaths[0]
                                                )
                                            );
                                        }
                                    }
                                }}
                                title="Select image file"
                            >
                                &hellip;
                            </button>
                        )}
                        {imageValue && (
                            <button
                                className="btn btn-secondary"
                                type="button"
                                onClick={() => {
                                    changeValue(undefined);
                                }}
                                title="Remove image"
                            >
                                <Icon icon="material:close" size={16} />
                            </button>
                        )}
                    </div>
                    {imageValue &&
                        !this.props.propertyInfo.disableBitmapPreview && (
                            <img
                                src={
                                    imageValue &&
                                    imageValue.startsWith("data:image/")
                                        ? imageValue
                                        : pathToFileURL(
                                              this.context.getAbsoluteFilePath(
                                                  imageValue || ""
                                              )
                                          ).href
                                }
                                style={{
                                    display: "block",
                                    maxWidth: "100%",
                                    margin: "auto",
                                    paddingTop: "5px"
                                }}
                            />
                        )}
                </div>
            );
        }
    }
);
