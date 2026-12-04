import React from "react";
import { dialog, getCurrentWindow } from "@electron/remote";

import { Icon } from "eez-studio-ui/icon";
import { FieldComponent } from "eez-studio-ui/generic-dialog";
import { ProjectContext } from "project-editor/project/context";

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
