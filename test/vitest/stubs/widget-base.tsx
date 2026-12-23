import React from "react";

/**
 * Stand-in for the widget base class.
 *
 * MarkdownWidget.render assigns the HTML and then calls super.render.
 * The base call only draws editor chrome and does not touch that HTML.
 */
export class Widget {
    static classInfo = { properties: [] as unknown[] };

    text?: string;

    render(
        _flowContext: unknown,
        _width: number,
        _height: number
    ): React.ReactNode {
        return null;
    }
}

export function makeDataPropertyInfo(name: string, extra?: object) {
    return { name, ...(extra || {}) };
}

export function makeStylePropertyInfo(name: string, label?: string) {
    return { name, label };
}
