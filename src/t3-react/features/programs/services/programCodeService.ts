/**
 * Control Basic source for the Programs drawer.
 *
 * A device keeps a program as byte code. Only the desktop editor knows how to turn that into text
 * and back, so the drawer asks the C++ for the text and hands the text back again: two webview
 * actions, 24 (PROGRAM_READ) and 25 (PROGRAM_WRITE), which run the same disassembler and compiler
 * the native BacnetProgramEdit window runs (BacnetWebView.cpp).
 */

import { API_BASE_URL } from '@t3-react/config/constants';

/** What a read answers: the program's text, as the desktop editor would show it. */
export interface ProgramCode {
	/** The Control Basic source, lines separated by `\n`. */
	code: string;
	/** Bytes the compiled program takes in the device's pool. */
	size: number;
	/** Bytes still free in that pool. */
	free: number;
}

/** What a write answers: the compiler's own words, and where the program now fits. */
export interface ProgramWriteResult {
	message: string;
	size: number;
	free: number;
}

const FFI_URL = `${API_BASE_URL}/api/t3000/ffi/call`;

/** One action, one answer: the C++ puts its refusal in `error`, so that is raised as a thrown Error. */
async function callFfi<T>(action: number, payload: Record<string, unknown>): Promise<T> {
	const response = await fetch(FFI_URL, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify({
			action,
			msgId: `${action}-${Date.now()}`,
			from: 'react_programs',
			...payload,
		}),
	});
	if (!response.ok) {
		throw new Error(`The device call failed (${response.status} ${response.statusText})`);
	}
	const json = await response.json();
	if (typeof json?.error === 'string' && json.error !== '') {
		throw new Error(json.error);
	}
	return json as T;
}

/** Read program `index` (0-based) from the device and disassemble it to Control Basic text. */
export async function readProgramCode(
	index: number,
	serialNumber?: number,
	objectInstance?: number
): Promise<ProgramCode> {
	const json = await callFfi<{ code?: string; size?: number; free?: number }>(24, {
		entryIndex: index,
		entryType: 6, // BAC_PRG
		serialNumber,
		objectInstance,
	});
	return {
		code: json.code ?? '',
		size: Number(json.size ?? 0),
		free: Number(json.free ?? 2000),
	};
}

/**
 * Compile Control Basic text and write it to program `index`.
 *
 * A program that does not compile is refused by the compiler, and its message arrives as the
 * rejection of this promise — the same words the desktop dialog would print.
 */
export async function writeProgramCode(
	index: number,
	code: string,
	serialNumber?: number,
	objectInstance?: number
): Promise<ProgramWriteResult> {
	const json = await callFfi<{ message?: string; size?: number; free?: number }>(25, {
		entryIndex: index,
		entryType: 6, // BAC_PRG
		serialNumber,
		objectInstance,
		code,
	});
	return {
		message: json.message ?? 'Resource Compile succeeded.',
		size: Number(json.size ?? 0),
		free: Number(json.free ?? 2000),
	};
}
