import DOMPurify from "dompurify";

// Project files and stored history items supply Tabulator data, column
// definitions and options. Tabulator writes many of those strings with
// innerHTML (html/lookup/money/tickCross formatters, column titles, group
// headers, footerElement, placeholder, langs, print header/footer, ...), so
// every string is treated as untrusted HTML before Tabulator sees it.

let purifier: ReturnType<typeof DOMPurify> | undefined;

function getPurifier() {
    if (!purifier) {
        // Own instance so hooks registered elsewhere on the shared default
        // instance do not change what is allowed here.
        purifier = DOMPurify(window);
    }
    return purifier;
}

// In HTML text, markup can only start with "<" followed by one of these.
const MARKUP_START = /<[a-zA-Z!/?]/;

export function sanitizeTabulatorHtml(value: string) {
    if (!MARKUP_START.test(value)) {
        return value;
    }
    return getPurifier().sanitize(value);
}

const SAFE_URL_SCHEMES = new Set(["http", "https", "mailto", "tel"]);

export function isSafeTabulatorHref(href: string) {
    // eslint-disable-next-line no-control-regex
    const normalized = href.replace(/[\u0000-\u0020\u007f-\u009f]/g, "");
    const scheme = /^([a-zA-Z][a-zA-Z0-9+.-]*):/.exec(normalized);
    return !scheme || SAFE_URL_SCHEMES.has(scheme[1].toLowerCase());
}

function safeLinkFormatter(this: any, ...args: any[]) {
    const el = this.lookupFormatter("link").apply(this, args);
    if (el instanceof Element) {
        const href = el.getAttribute("href");
        if (href != null && !isSafeTabulatorHref(href)) {
            el.removeAttribute("href");
        }
    }
    return el;
}

function sanitizeValue(value: any, key: string | undefined): any {
    if (typeof value === "string") {
        if (value === "link" && key && /formatter(print|htmloutput|clipboard)?$/i.test(key)) {
            return safeLinkFormatter;
        }
        return sanitizeTabulatorHtml(value);
    }

    if (Array.isArray(value)) {
        return value.map(item => sanitizeValue(item, undefined));
    }

    if (value && typeof value === "object") {
        if (Object.getPrototypeOf(value) !== Object.prototype && Object.getPrototypeOf(value) !== null) {
            return value;
        }
        const result: any = {};
        for (const [k, v] of Object.entries(value)) {
            Object.defineProperty(result, sanitizeTabulatorHtml(k), {
                value: sanitizeValue(v, k),
                enumerable: true,
                writable: true,
                configurable: true
            });
        }
        return result;
    }

    return value;
}

// Functions (persistence callbacks set by the caller) are kept as they are;
// project JSON cannot contain them.
export function sanitizeTabulatorOptions<T>(options: T): T {
    return sanitizeValue(options, undefined);
}
