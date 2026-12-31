import { backgroundAnsi, foregroundAnsi, rgbColor, type TerminalColorMode } from "./colors.ts";
import type { RgbColor } from "./terminal-colors.ts";
import { visibleWidth } from "./utils.ts";

const SCREEN_COLOR_PATTERN = /^#([0-9a-fA-F]{6})$/;

export function parseScreenColor(hex: string): RgbColor {
	const match = SCREEN_COLOR_PATTERN.exec(hex);
	if (match === null) throw new Error(`Invalid screen color: ${hex}`);
	const value = Number.parseInt(match[1]!, 16);
	return { r: (value >>> 16) & 0xff, g: (value >>> 8) & 0xff, b: value & 0xff };
}

export const parseScreenBackground = parseScreenColor;

export function screenBackgroundAnsi(
	background: RgbColor | undefined,
	mode: TerminalColorMode,
): string {
	if (background === undefined) return "";
	return backgroundAnsi(rgbColor(background.r, background.g, background.b), mode);
}

export function screenForegroundAnsi(
	foreground: RgbColor | undefined,
	mode: TerminalColorMode,
): string {
	if (foreground === undefined) return "";
	return foregroundAnsi(rgbColor(foreground.r, foreground.g, foreground.b), mode);
}

export function paintScreenLineBackground(
	line: string,
	width: number,
	backgroundAnsiCode: string,
	foregroundAnsiCode = "",
): string {
	if (backgroundAnsiCode.length === 0 && foregroundAnsiCode.length === 0) return line;
	let output = foregroundAnsiCode + backgroundAnsiCode;
	let cursor = 0;
	for (const match of line.matchAll(/\x1b\[([0-9;]*)m/g)) {
		const index = match.index ?? 0;
		output += line.slice(cursor, index) + match[0];
		const params = match[1] ?? "";
		if (resetsForeground(params)) output += foregroundAnsiCode;
		if (resetsBackground(params)) output += backgroundAnsiCode;
		cursor = index + match[0].length;
	}
	output += line.slice(cursor);
	const used = visibleWidth(line);
	if (used < width) output += " ".repeat(width - used);
	return `${output}\x1b[49m\x1b[39m`;
}

function resetsForeground(params: string): boolean {
	if (params.length === 0) return true;
	return params.split(";").some((param) => param === "" || param === "0" || param === "39");
}

function resetsBackground(params: string): boolean {
	if (params.length === 0) return true;
	return params.split(";").some((param) => param === "" || param === "0" || param === "49");
}
