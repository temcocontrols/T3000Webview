# Cross-site scripting

Four findings. All of them are stored or pasted content rendered as HTML or SVG in the browser. They matter more once finding 12 is merged, because a script that runs in the host UI can call `GET /auth/local-token` from loopback and then use that credential. Closing these does not depend on that order. They can land in parallel with the API fixes.

## 26. Design Hub drawing background color is written into SVG

**Severity:** medium. Scanner location: `src/t3-react/features/design-hub/services/shapePreview.tsx`.

**What it is.** `drawingToSvg` puts `backgroundColor` into the `fill` attribute of a rectangle. `DrawingPreview.tsx` and `CompareDrawings.tsx` assign that string with `dangerouslySetInnerHTML`. A color value that breaks out of the attribute runs as markup when the preview is shown. Other paint fields in `shapeToSvg` already go through `escapeXml`. The background did not.

**Pull requests.** Tests: [#68](https://github.com/temcocontrols/T3000Webview/pull/68). Fix: [#70](https://github.com/temcocontrols/T3000Webview/pull/70).

**Does the fix look sound.** Yes. The background is passed through the existing `escapeXml`, which escapes `&`, `<`, `>`, and `"`. The attribute is double-quoted, so a single quote inside the value does not break out. A value such as a closing tag or an extra attribute is encoded and stays inside `fill`.

**Recommendation: Merge** with [#68](https://github.com/temcocontrols/T3000Webview/pull/68).

## 27. Project markdown is rendered as HTML

**Severity:** high. Scanner location: `src/lib/eez-studio/project-editor/flow/components/widgets/dashboard/markdown.tsx`.

**What it is.** Showdown turns project markdown, readme text, documentation, and the wizard platform description into HTML, and the result is passed to `dangerouslySetInnerHTML` with no sanitizer. A project file from someone else can run script in a page that can reach the local API. The readme editor also opens links with Electron `shell.openExternal` with no scheme check.

**Pull requests.** Tests: [#84](https://github.com/temcocontrols/T3000Webview/pull/84). Fix: [#88](https://github.com/temcocontrols/T3000Webview/pull/88).

**Does the fix look sound.** Yes. New `sanitizeMarkdownHtml` parses the HTML in a document created with `createHTMLDocument` (no browsing context) and runs DOMPurify 3.2.6, which is already a dependency. The allowlist is formatting tags plus `a` and `img`. Attributes are limited to `alt`, `class`, `href`, `id`, `src`, and `title`. Data and ARIA attributes are off. `href` and `src` must match the safe-URL check, which allows `http`, `https`, `mailto`, and relative URLs, and strips characters browsers ignore in a scheme, so a padded `javascript:` URL is removed. If DOMPurify reports that it cannot run, the HTML is escaped instead of inserted. The same helper is used for the dashboard widget, the readme, the documentation browser, and the wizard. `openLink` returns unless the URL is `http`, `https`, or `mailto`.

A protocol-relative URL (`//host/...`) still passes the safe-URL check because it does not start with a letter. That can load an image or be a link target. It does not execute script under this allowlist. Worth tightening later. It is not a reason to hold the pull request.

**Recommendation: Merge** with [#84](https://github.com/temcocontrols/T3000Webview/pull/84).

## 28. HVAC symbol colors are spliced into SVG markup

**Severity:** high. Scanner location: `src/lib/t3-hvac/Basic/B.Symbol.ts` (and the Vue copy under `src/lib/vue/T3000/Hvac/Basic/B.Symbol.ts`).

**What it is.** Symbol rebuild replaces color, width, and opacity placeholders by string substitution into the SVG, then parses that string. A color that closes the attribute and adds a handler or a script element runs when the symbol is rebuilt. Drawings are shared, so one operator's file reaches another operator's browser.

**Pull requests.** Tests: [#102](https://github.com/temcocontrols/T3000Webview/pull/102). Fix: [#106](https://github.com/temcocontrols/T3000Webview/pull/106).

**Does the fix look sound.** Yes for the placeholder values. The built-in template is parsed first. Placeholder values are written with `setAttribute`, which cannot add elements or attributes. `SetFillColor` and `SetStrokeColor` keep a value only when `SanitizeColor` accepts hex, `rgb`/`rgba`/`hsl`/`hsla`, a local `url(#id)`, or a single keyword. Opacity and width setters keep only a finite number. An invalid color falls back to the placeholder default instead of the caller string. Both the HVAC copy and the Vue copy are updated.

`srcSymbolSvg` is still concatenated into the template string before parse. The pull request treats that as the built-in symbol template, not as drawing data. If a drawing can replace `srcSymbolSvg`, that string is still parsed as markup. Confirm that field is only the built-in template. The color path the finding describes no longer is.

**Recommendation: Merge** with [#102](https://github.com/temcocontrols/T3000Webview/pull/102).

## 29. Pasted clipboard HTML is parsed by jQuery in the live document

**Severity:** medium. Scanner location: `src/lib/t3-hvac/Opt/Clipboard/T3Clipboard.ts` (and the Vue copy).

**What it is.** `GetHTMLAsObject` feeds clipboard HTML to the jQuery HTML constructor (`$("<html>...")`). jQuery parses that in the live document, so a handler or script in the pasted HTML runs. The text clipboard is also concatenated into the HTML copied back out, unsanitized.

**Pull requests.** Tests: [#104](https://github.com/temcocontrols/T3000Webview/pull/104). Fix: [#110](https://github.com/temcocontrols/T3000Webview/pull/110).

**Does the fix look sound.** Yes for this sink. Paste HTML is parsed with `DOMParser` into a document that has no browsing context, and the nodes are then wrapped for the existing header reader. `GetHeaderFromHTML` in the current file returns an empty string and does not insert those nodes into the page. Parsing no longer goes through the jQuery HTML constructor, which is what executed the payload. Text placed into clipboard HTML is passed through `EscapeHTMLText` (`&`, `<`, `>`, `"`, `'`). Both copies of `T3Clipboard.ts` are updated. The comment-stripping `replace` still runs once on the first `<!--` and `-->` only; that no longer reaches a live parser.

A later change that appends those parsed nodes to the document would activate event-handler attributes. Nothing in this path does that today.

**Recommendation: Merge** with [#104](https://github.com/temcocontrols/T3000Webview/pull/104).
