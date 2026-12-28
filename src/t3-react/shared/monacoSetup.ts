/**
 * Monaco, from this application's own copy.
 *
 * `@monaco-editor/react` fetches the editor from a CDN unless it is told otherwise, and a machine with
 * no route to that CDN (an intranet one, or a browser behind a proxy) sits on "Loading..." for ever.
 * The editor is a dependency of the application already, so the loader is pointed at it and its
 * worker at the local build.
 */

import * as monaco from 'monaco-editor';
import { loader } from '@monaco-editor/react';
import editorWorker from 'monaco-editor/esm/vs/editor/editor.worker?worker';

(self as unknown as { MonacoEnvironment: unknown }).MonacoEnvironment = {
	getWorker: () => new editorWorker(),
};

loader.config({ monaco });
