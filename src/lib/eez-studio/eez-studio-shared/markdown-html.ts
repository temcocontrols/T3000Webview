import DOMPurify from "dompurify";

// Markdown comes from project files, readme files and documentation that may
// have been authored by someone else, and the page it lands in can reach the
// local API (and Node in the desktop shell). Only plain formatting survives.
const ALLOWED_TAGS = [
    "a",
    "b",
    "blockquote",
    "br",
    "code",
    "del",
    "div",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "img",
    "li",
    "ol",
    "p",
    "pre",
    "s",
    "span",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "u",
    "ul"
];

const ALLOWED_ATTR = ["alt", "class", "href", "id", "src", "title"];

const SAFE_URL = /^(?:(?:https?|mailto):|[^a-z]|[a-z0-9+.-]+(?:[^a-z0-9+.\-:]|$))/i;

// Browsers ignore these characters when parsing a URL scheme.
const URL_IGNORED_CHARS =
    /[\u0000-\u0020\u00A0\u1680\u180E\u2000-\u2029\u205F\u3000]/g;

function isSafeUrl(value: string) {
    return SAFE_URL.test(value.replace(URL_IGNORED_CHARS, ""));
}

let purifier: ReturnType<typeof DOMPurify> | undefined;

function getPurifier() {
    if (!purifier) {
        purifier = DOMPurify(typeof window !== "undefined" ? window : undefined);
        purifier.addHook("afterSanitizeAttributes", node => {
            for (const attr of ["href", "src"]) {
                const value = node.getAttribute(attr);
                if (value != null && !isSafeUrl(value)) {
                    node.removeAttribute(attr);
                }
            }
        });
    }
    return purifier;
}

function escapeHtml(text: string) {
    return text
        .replace(/&/g, "&amp;")
        .replace(/</g, "&lt;")
        .replace(/>/g, "&gt;")
        .replace(/"/g, "&quot;")
        .replace(/'/g, "&#39;");
}

export function sanitizeMarkdownHtml(html: string): string {
    const instance = getPurifier();
    if (!instance.isSupported) {
        return escapeHtml(html);
    }
    // Parse in a document without a browsing context so nothing in the markup
    // can load or run before it is sanitized.
    const inert = document.implementation.createHTMLDocument("");
    inert.body.innerHTML = html;
    return instance.sanitize(inert.body, {
        ALLOWED_TAGS,
        ALLOWED_ATTR,
        ALLOW_DATA_ATTR: false,
        ALLOW_ARIA_ATTR: false,
        ALLOWED_URI_REGEXP: SAFE_URL
    }) as string;
}
