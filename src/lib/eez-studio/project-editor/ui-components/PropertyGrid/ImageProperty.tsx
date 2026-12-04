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
                hasClipboardImage: observable
            });
        }

        interval: any;
        hasClipboardImage: boolean;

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
                const reader = new FileReader();
                reader.onload = () => changeValue(String(reader.result));
                reader.onerror = () =>
                    notification.error("Could not read that file.");
                reader.readAsDataURL(file);
            };
            input.click();
        }

        componentDidMount(): void {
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

        componentWillUnmount(): void {
            clearInterval(this.interval);
        }

        render() {
            const { propertyInfo, readOnly, value, changeValue } = this.props;

            const imageValue = value || "";
            const embeddedImage = imageValue.startsWith("data:image");

            return (
                <div style={{ width: "100%" }}>
                    <div className="input-group">
                        <input
                            type="text"
                            className="form-control"
                            value={
                                embeddedImage ? "<embedded image>" : imageValue
                            }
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
                                    changeValue(
                                        clipboard.readImage().toDataURL()
                                    );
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
                                                    if (!err) {
                                                        changeValue(
                                                            "data:image/png;base64," +
                                                                data
                                                        );
                                                    }
                                                }
                                            );
                                        } else {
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
