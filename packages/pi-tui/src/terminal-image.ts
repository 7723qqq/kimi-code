import { execSync } from "node:child_process";
import { homedir } from "node:os";
import { isAbsolute } from "node:path";
import { pathToFileURL } from "node:url";
import type { TerminalColorMode } from "./colors.ts";
import { sanitizeTerminalPayload } from "./terminal-sanitize.ts";
import { visibleWidth } from "./utils.ts";

export type ImageProtocol = "kitty" | "iterm2" | "sixel" | null;

export interface TerminalCapabilities {
	images: ImageProtocol;
	trueColor: boolean;
	hyperlinks: boolean;
}

export interface CellDimensions {
	widthPx: number;
	heightPx: number;
}

export interface ImageDimensions {
	widthPx: number;
	heightPx: number;
}

export interface ImageRenderOptions {
	maxWidthCells?: number;
	maxHeightCells?: number;
	preserveAspectRatio?: boolean;
	/** Kitty image ID. If provided, reuses/replaces existing image with this ID. */
	imageId?: number;
	/** Whether Kitty should apply its default cursor movement after placement. */
	moveCursor?: boolean;
}

let cachedCapabilities: TerminalCapabilities | null = null;
/** True when the cache was set explicitly (setCapabilities), not derived from the environment. */
let capabilitiesExplicitlySet = false;
let capabilityOverrides: Partial<TerminalCapabilities> = {};

/**
 * True while the image protocol is the environment's Windows Terminal guess
 * rather than something the terminal confirmed.
 *
 * `WT_SESSION` is set by every Windows Terminal version, and sixel only
 * arrived in Preview 1.22 — stable builds did not render it for a long time
 * after. The guess must be confirmable by the startup probe, so it cannot
 * suppress that probe the way a positive identification does.
 */
let imagesProtocolGuessed = false;

export function imagesProtocolIsGuessed(): boolean {
	return imagesProtocolGuessed;
}

// Default cell dimensions - updated by TUI when terminal responds to query
let cellDimensions: CellDimensions = { widthPx: 9, heightPx: 18 };

export function getCellDimensions(): CellDimensions {
	return cellDimensions;
}

export function setCellDimensions(dims: CellDimensions): void {
	cellDimensions = dims;
}

/**
 * Checks whether the attached tmux client forwards OSC 8 hyperlinks to the
 * outer terminal. tmux only re-emits them when its `client_termfeatures` lists
 * `hyperlinks`, and strips them otherwise. On any error fallbacks `false`.
 */
function probeTmuxHyperlinks(): boolean {
	try {
		const termfeatures = execSync("tmux display-message -p '#{client_termfeatures}'", {
			encoding: "utf8",
			timeout: 250,
			stdio: ["ignore", "pipe", "ignore"],
		});
		return termfeatures
			.split(",")
			.map((feature) => feature.trim())
			.includes("hyperlinks");
	} catch {
		return false;
	}
}

function detectCapabilitiesFromEnvironment(tmuxForwardsHyperlink: () => boolean): TerminalCapabilities {
	const termProgram = process.env["TERM_PROGRAM"]?.toLowerCase() || "";
	const terminalEmulator = process.env["TERMINAL_EMULATOR"]?.toLowerCase() || "";
	const term = process.env["TERM"]?.toLowerCase() || "";
	const colorTerm = process.env["COLORTERM"]?.toLowerCase() || "";
	const hasTrueColorHint = colorTerm === "truecolor" || colorTerm === "24bit";
	const isWindowsConsole = process.platform === "win32";

	// Emit OSC 8 hyperlinks only when tmux confirms it forwards.
	// Image protocols are unreliable under tmux, so leave `images: null`.
	if (process.env["TMUX"] || term.startsWith("tmux")) {
		return { images: null, trueColor: hasTrueColorHint, hyperlinks: tmuxForwardsHyperlink() };
	}

	// screen does not forward OSC 8 hyperlinks, so keep them off there.
	if (term.startsWith("screen")) {
		return { images: null, trueColor: hasTrueColorHint, hyperlinks: false };
	}

	// Zellij does not reliably pass outer terminal graphics protocols through.
	if (process.env["ZELLIJ"] || process.env["ZELLIJ_SESSION_NAME"]) {
		return { images: null, trueColor: hasTrueColorHint, hyperlinks: true };
	}

	// Check embedded editor terminals before outer terminal environment variables
	// that are inherited when VS Code or Zed is launched from another terminal.
	if (termProgram === "vscode" || termProgram === "zed") {
		return { images: null, trueColor: true, hyperlinks: true };
	}

	// Orca supports Kitty graphics but only advertises it through ORCA_IMAGE_PROTOCOL. Require
	// both signals so Orca releases predating that advertisement keep the text fallback instead
	// of reserving image rows that nothing renders.
	if (termProgram === "orca" && process.env["ORCA_IMAGE_PROTOCOL"] === "kitty") {
		return { images: "kitty", trueColor: true, hyperlinks: true };
	}

	if (process.env["KITTY_WINDOW_ID"] || termProgram === "kitty") {
		return { images: "kitty", trueColor: true, hyperlinks: true };
	}

	if (termProgram === "ghostty" || term.includes("ghostty") || process.env["GHOSTTY_RESOURCES_DIR"]) {
		return { images: "kitty", trueColor: true, hyperlinks: true };
	}

	if (process.env["WEZTERM_PANE"] || termProgram === "wezterm") {
		return { images: "kitty", trueColor: true, hyperlinks: true };
	}

	// Warp supports the Kitty graphics protocol and OSC 8 hyperlinks.
	if (termProgram === "warpterminal" || process.env["WARP_SESSION_ID"] || process.env["WARP_TERMINAL_SESSION_UUID"]) {
		return { images: "kitty", trueColor: true, hyperlinks: true };
	}

	if (process.env["ITERM_SESSION_ID"] || termProgram === "iterm.app") {
		return { images: "iterm2", trueColor: true, hyperlinks: true };
	}

	if (process.env["WT_SESSION"]) {
		// Windows Terminal 1.22+ renders sixel and its ConPTY passes the DCS
		// through from client applications. Older terminals on Windows fall
		// through to the platform default below.
		return { images: "sixel", trueColor: true, hyperlinks: true };
	}

	// Alacritty supports truecolor and OSC 8 hyperlinks, but official upstream
	// Alacritty does not support Sixel graphics.
	const isAlacritty =
		termProgram === "alacritty" || term.startsWith("alacritty") || Boolean(process.env["ALACRITTY_WINDOW_ID"]);
	if (isAlacritty) {
		return { images: null, trueColor: true, hyperlinks: true };
	}

	// Sixel-capable terminals that identify themselves through TERM.
	if (
		term.startsWith("foot") ||
		term.startsWith("mlterm") ||
		term.startsWith("yaft") ||
		term.startsWith("contour") ||
		term.startsWith("rio") ||
		process.env["MLTERM"]
	) {
		return { images: "sixel", trueColor: true, hyperlinks: true };
	}

	if (terminalEmulator === "jetbrains-jediterm") {
		return { images: null, trueColor: true, hyperlinks: false };
	}

	// Windows Terminal does not always set WT_SESSION, for example when it hosts
	// a cmd.exe launched directly from Win+R. Modern Windows consoles support
	// truecolor; keep hyperlinks off unless we positively detected support above.
	if (isWindowsConsole) {
		return { images: null, trueColor: true, hyperlinks: false };
	}

	// Unknown terminal: be conservative. OSC 8 is rendered invisibly as "just
	// text" on terminals that swallow it, which means the URL disappears from
	// the rendered output. Default to the legacy `text (url)` behavior unless we
	// have positively identified a hyperlink-capable terminal above.
	return { images: null, trueColor: hasTrueColorHint, hyperlinks: false };
}

function parseBooleanCapabilityOverride(value: string | undefined): boolean | undefined {
	return value === "1" ? true : value === "0" ? false : undefined;
}

export function detectCapabilities(tmuxForwardsHyperlink: () => boolean = probeTmuxHyperlinks): TerminalCapabilities {
	const hyperlinks = parseBooleanCapabilityOverride(process.env["PI_HYPERLINKS"]);
	const detected = detectCapabilitiesFromEnvironment(
		hyperlinks === undefined ? tmuxForwardsHyperlink : () => hyperlinks,
	);
	const imageProtocol = process.env["PI_IMAGE_PROTOCOL"]?.toLowerCase();
	const images =
		imageProtocol === "kitty" || imageProtocol === "iterm2" || imageProtocol === "sixel"
			? imageProtocol
			: imageProtocol === "none" || imageProtocol === "0"
				? null
				: undefined;
	imagesProtocolGuessed =
		images === undefined && process.env["WT_SESSION"] !== undefined && detected.images === "sixel";
	const trueColor = parseBooleanCapabilityOverride(process.env["PI_TRUE_COLOR"]);
	return {
		...detected,
		...(images !== undefined ? { images } : {}),
		...(trueColor !== undefined ? { trueColor } : {}),
		...(hyperlinks !== undefined ? { hyperlinks } : {}),
	};
}

export function getCapabilities(): TerminalCapabilities {
	if (!cachedCapabilities) {
		const hyperlinks = capabilityOverrides.hyperlinks;
		cachedCapabilities = {
			...detectCapabilities(hyperlinks === undefined ? undefined : () => hyperlinks),
			...capabilityOverrides,
		};
	}
	return cachedCapabilities;
}

export function getTerminalColorMode(capabilities: TerminalCapabilities = getCapabilities()): TerminalColorMode {
	return capabilities.trueColor ? "truecolor" : "256color";
}

export type ImageCapabilityResponse = { kind: "detected"; protocol: ImageProtocol } | { kind: "unsupported" };

/**
 * Parse a terminal reply to the image-capability queries sent at startup
 * (Kitty graphics query `\x1b_Gi=1,a=q,s=1\x1b\\` and DA1 `\x1b[c`).
 * Returns `{ kind: "detected" }` when the reply proves a protocol,
 * `{ kind: "unsupported" }` when the reply explicitly reports no support,
 * and null when the data is not a capability response at all.
 */
export function parseImageCapabilityResponse(data: string): ImageCapabilityResponse | null {
	// Kitty graphics query reply: ESC _ G i=1 ; OK ESC \ (supported) or
	// ESC _ G i=1 ; ENOENT ESC \ (unsupported). Match unanchored so replies
	// batched with cell-size or other terminal responses are not dropped.
	const kittyMatch = /\x1b_Gi=1;([A-Z]+)\x1b\\/.exec(data);
	if (kittyMatch) {
		return kittyMatch[1] === "OK" ? { kind: "detected", protocol: "kitty" } : { kind: "unsupported" };
	}
	// DA1 reply: ESC [ ? <params> c. In DEC VT standards, parameter 4 reports
	// sixel graphics (parameter 62 is VT220 conformance level, not sixel).
	const da1Match = /\x1b\[\?([0-9;]*)c/.exec(data);
	if (da1Match) {
		const params = da1Match[1]!.split(";");
		return params.includes("4") ? { kind: "detected", protocol: "sixel" } : { kind: "unsupported" };
	}
	return null;
}

export function resetCapabilitiesCache(): void {
	cachedCapabilities = null;
	capabilitiesExplicitlySet = false;
	imagesProtocolGuessed = false;
}

/** Override selected auto-detected capabilities. */
export function setCapabilityOverrides(overrides: Partial<TerminalCapabilities>): void {
	if (
		capabilityOverrides.images === overrides.images &&
		capabilityOverrides.trueColor === overrides.trueColor &&
		capabilityOverrides.hyperlinks === overrides.hyperlinks
	) {
		return;
	}
	capabilityOverrides = { ...overrides };
	cachedCapabilities = null;
	imagesProtocolGuessed = false;
}

/** Override the cached capabilities. Useful in tests to exercise both code paths. */
export function setCapabilities(caps: TerminalCapabilities): void {
	cachedCapabilities = caps;
	capabilitiesExplicitlySet = true;
	imagesProtocolGuessed = false;
}

/**
 * True when the capabilities cache was set explicitly via
 * {@link setCapabilities} (tests, alt-screen temporary overrides) rather
 * than derived from the environment. Callers that probe the terminal
 * dynamically (the startup image-capability query) must skip the probe when
 * the cache was explicitly pinned.
 */
export function isCapabilitiesExplicitlySet(): boolean {
	return capabilitiesExplicitlySet;
}

const KITTY_PREFIX = "\x1b_G";
const ITERM2_PREFIX = "\x1b]1337;File=";
// Sixel arrives as a DCS string whose parameters carry the aspect ratio and
// background select, so match the introducer rather than a fixed prefix.
const SIXEL_DCS = /\x1bP[0-9;]*q/;
const SIXEL_DCS_START = /^\x1bP[0-9;]*q/;

export function isImageLine(line: string): boolean {
	// Fast path: sequence at line start (single-row images)
	if (line.startsWith(KITTY_PREFIX) || line.startsWith(ITERM2_PREFIX) || SIXEL_DCS_START.test(line)) {
		return true;
	}
	// Slow path: sequence elsewhere (multi-row images have cursor-up prefix)
	return line.includes(KITTY_PREFIX) || line.includes(ITERM2_PREFIX) || SIXEL_DCS.test(line);
}

/**
 * Cells covered by the image placement on an image line. Rows are relative to the line; columns are
 * absolute, with `endCol` exclusive and `Infinity` when the image width cannot be read.
 */
export interface ImageLineExtent {
	firstRow: number;
	lastRow: number;
	startCol: number;
	endCol: number;
}

/**
 * Return the cells an image line draws over. Kitty places the image at the line and extends it
 * downward; iTerm2 lines move the cursor up before drawing, so the image ends at the line.
 */
export function getImageLineExtent(line: string): ImageLineExtent | undefined {
	const kittyStart = line.indexOf(KITTY_PREFIX);
	if (kittyStart !== -1) {
		const controls = /\x1b_G([^;]*);/.exec(line)?.[1] ?? "";
		const columnValue = /(?:^|,)c=(\d+)(?:,|$)/.exec(controls)?.[1];
		const columns =
			columnValue === undefined
				? getRegisteredKittyImageMetadataFromControls(controls)?.columns
				: Number.parseInt(columnValue, 10);
		const startCol = visibleWidth(line.slice(0, kittyStart));
		const rows = getKittyImagePlacementRows(line) ?? 1;
		return { firstRow: 0, lastRow: rows - 1, startCol, endCol: startCol + (columns ?? Infinity) };
	}
	const iterm2Start = line.indexOf(ITERM2_PREFIX);
	if (iterm2Start !== -1) {
		const before = line.slice(0, iterm2Start);
		const moveUp = /\x1b\[(\d+)A$/.exec(before);
		// Only a plain cell count is a known width; `auto`, pixel and percent widths depend on the image.
		const columnValue = /[;=]width=(\d+)[;:]/.exec(line.slice(iterm2Start))?.[1];
		// visibleWidth counts the cursor-up sequence as text, so measure only what precedes it.
		const startCol = visibleWidth(moveUp ? before.slice(0, moveUp.index) : before);
		return {
			firstRow: moveUp ? -Number.parseInt(moveUp[1]!, 10) : 0,
			lastRow: 0,
			startCol,
			endCol: startCol + (columnValue === undefined ? Infinity : Number.parseInt(columnValue, 10)),
		};
	}
	const sixelMatch = SIXEL_DCS.exec(line);
	if (sixelMatch === null) return undefined;
	const before = line.slice(0, sixelMatch.index);
	const moveUp = /\x1b\[(\d+)A$/.exec(before);
	const rasterMatch = /^"1;1;(\d+);(\d+)/.exec(line.slice(sixelMatch.index + sixelMatch[0].length));
	const cell = getCellDimensions();
	const columns = rasterMatch ? Math.max(1, Math.ceil(Number.parseInt(rasterMatch[1]!, 10) / cell.widthPx)) : undefined;
	const startCol = visibleWidth(moveUp ? before.slice(0, moveUp.index) : before);
	return {
		firstRow: moveUp ? -Number.parseInt(moveUp[1]!, 10) : 0,
		lastRow: 0,
		startCol,
		endCol: startCol + (columns ?? Infinity),
	};
}

/** Remove Kitty, iTerm2, and Sixel image sequences, including cursor-up prefixes, keeping the text. */
export function stripImageSequences(line: string): string {
	return line
		.replace(/\x1b_G[^\x1b]*\x1b\\/g, "")
		.replace(/(?:\x1b\[\d+A)?\x1b\]1337;File=[^\x07]*\x07/g, "")
		.replace(/(?:\x1b\[\d+A)?\x1bP[0-9;]*q[^\x1b]*\x1b\\/g, "");
}

export interface ImageCommand {
	readonly column: number;
	readonly sequence: string;
}

// A Kitty image sent in chunks is one command.
const IMAGE_COMMAND =
	/(?:\x1b_G[^\x1b]*\x1b\\)+|(?:\x1b\[\d+A)?\x1b\]1337;File=[^\x07]*\x07|(?:\x1b\[\d+A)?\x1bP[0-9;]*q[^\x1b]*\x1b\\/g;

export function splitImageLine(line: string): { readonly text: string; readonly commands: ImageCommand[] } {
	let text = "";
	let end = 0;
	const commands: ImageCommand[] = [];
	for (const match of line.matchAll(IMAGE_COMMAND)) {
		text += line.slice(end, match.index);
		commands.push({ column: visibleWidth(text), sequence: match[0] });
		end = match.index + match[0].length;
	}
	return { text: text + line.slice(end), commands };
}

/**
 * Generate a random image ID for Kitty graphics protocol.
 * Uses random IDs to avoid collisions between different module instances
 * (e.g., main app vs extensions).
 */
export function allocateImageId(): number {
	// Use random ID in range [1, 0xffffffff] to avoid collisions
	return Math.floor(Math.random() * 0xfffffffe) + 1;
}

export function encodeKitty(
	base64Data: string,
	options: {
		columns?: number;
		rows?: number;
		imageId?: number;
		/** Whether Kitty should apply its default cursor movement after placement. Default: true. */
		moveCursor?: boolean;
		/** The part of the image to show, in its pixels. Default: all of it. */
		source?: { readonly x: number; readonly y: number; readonly width: number; readonly height: number };
	} = {},
): string {
	const CHUNK_SIZE = 4096;

	const params: string[] = ["a=T", "f=100", "q=2"];

	if (options.moveCursor === false) params.push("C=1");
	if (options.columns) params.push(`c=${options.columns}`);
	if (options.rows) params.push(`r=${options.rows}`);
	if (options.imageId) params.push(`i=${options.imageId}`);
	const { source } = options;
	if (source) params.push(`x=${source.x}`, `y=${source.y}`, `w=${source.width}`, `h=${source.height}`);

	if (base64Data.length <= CHUNK_SIZE) {
		return `\x1b_G${params.join(",")};${base64Data}\x1b\\`;
	}

	const chunks: string[] = [];
	let offset = 0;
	let isFirst = true;

	while (offset < base64Data.length) {
		const chunk = base64Data.slice(offset, offset + CHUNK_SIZE);
		const isLast = offset + CHUNK_SIZE >= base64Data.length;

		if (isFirst) {
			chunks.push(`\x1b_G${params.join(",")},m=1;${chunk}\x1b\\`);
			isFirst = false;
		} else if (isLast) {
			chunks.push(`\x1b_Gm=0;${chunk}\x1b\\`);
		} else {
			chunks.push(`\x1b_Gm=1;${chunk}\x1b\\`);
		}

		offset += CHUNK_SIZE;
	}

	return chunks.join("");
}

/**
 * Delete a Kitty graphics image by ID.
 * Uses uppercase 'I' to also free the image data.
 */
export function deleteKittyImage(imageId: number): string {
	return `\x1b_Ga=d,d=I,i=${imageId},q=2\x1b\\`;
}

/**
 * Delete all visible Kitty graphics images.
 * Uses uppercase 'A' to also free the image data.
 */
export function deleteAllKittyImages(): string {
	return "\x1b_Ga=d,d=A,q=2\x1b\\";
}

/** Delete all visible Kitty placements while retaining their uploaded image data. */
export function deleteAllKittyPlacements(): string {
	return "\x1b_Ga=d,d=a,q=2\x1b\\";
}

export function encodeITerm2(
	base64Data: string,
	options: {
		width?: number | string;
		height?: number | string;
		name?: string;
		preserveAspectRatio?: boolean;
		inline?: boolean;
	} = {},
): string {
	const params: string[] = [
		`inline=${options.inline !== false ? 1 : 0}`,
		`size=${Buffer.byteLength(base64Data, "base64")}`,
	];

	if (options.width !== undefined) params.push(`width=${options.width}`);
	if (options.height !== undefined) params.push(`height=${options.height}`);
	if (options.name) {
		const nameBase64 = Buffer.from(options.name).toString("base64");
		params.push(`name=${nameBase64}`);
	}
	if (options.preserveAspectRatio === false) {
		params.push("preserveAspectRatio=0");
	}

	return `\x1b]1337;File=${params.join(";")}:${base64Data}\x07`;
}

export interface ImageCellSize {
	columns: number;
	rows: number;
}

export interface KittyImageMetadata extends ImageCellSize {
	imageId: number;
	widthPx: number;
	heightPx: number;
}

interface RegisteredKittyImageMetadata extends KittyImageMetadata {
	transmissionGeneration: number;
}

export interface KittyImagePlacement {
	imageId: number;
	transmissionGeneration: number;
	transmissionBytes: number;
	estimatedDecodedBytes: number;
	sequence: string;
	replacementLine: string;
}

const kittyImageMetadata = new Map<number, RegisteredKittyImageMetadata>();
let kittyTransmissionGeneration = 0;
// Tallest registered image. Bounds backward searches for image lines above a
// viewport: no image line further up than this can reach into it.
let maxKittyImageRows = 0;

export function registerKittyImageMetadata(metadata: KittyImageMetadata): void {
	kittyTransmissionGeneration += 1;
	maxKittyImageRows = Math.max(maxKittyImageRows, metadata.rows);
	kittyImageMetadata.delete(metadata.imageId);
	kittyImageMetadata.set(metadata.imageId, {
		...metadata,
		transmissionGeneration: kittyTransmissionGeneration,
	});
	if (kittyImageMetadata.size > 1000) {
		const oldestImageId = kittyImageMetadata.keys().next().value;
		if (oldestImageId !== undefined) kittyImageMetadata.delete(oldestImageId);
	}
}

/** Return the row height of the tallest Kitty image registered so far. */
export function getMaxKittyImageRows(): number {
	return maxKittyImageRows;
}

function getRegisteredKittyImageMetadataFromControls(controls: string): RegisteredKittyImageMetadata | undefined {
	const imageId = /(?:^|,)i=(\d+)(?:,|$)/.exec(controls)?.[1];
	return imageId === undefined ? undefined : kittyImageMetadata.get(Number.parseInt(imageId, 10));
}

function getExplicitKittyImageRows(controls: string): number | undefined {
	const value = /(?:^|,)r=(\d+)(?:,|$)/.exec(controls)?.[1];
	if (value === undefined) return undefined;
	const rows = Number.parseInt(value, 10);
	return rows > 0 ? rows : undefined;
}

/** Read the number of rows covered by an image placement without scanning its payload. */
export function getKittyImagePlacementRows(line: string): number | undefined {
	const controls = /\x1b_G([^;]*);/.exec(line)?.[1];
	if (controls === undefined) return undefined;
	const explicitRows = getExplicitKittyImageRows(controls);
	if (explicitRows !== undefined) return explicitRows;
	return getRegisteredKittyImageMetadataFromControls(controls)?.rows;
}
function getRegisteredKittyImageMetadata(line: string): RegisteredKittyImageMetadata | undefined {
	const controls = /\x1b_G([^;]*);/.exec(line)?.[1];
	if (!controls) return undefined;
	const imageId = /(?:^|,)i=(\d+)(?:,|$)/.exec(controls)?.[1];
	return imageId === undefined ? undefined : kittyImageMetadata.get(Number.parseInt(imageId, 10));
}

export function getKittyImageMetadata(line: string): KittyImageMetadata | undefined {
	const metadata = getRegisteredKittyImageMetadata(line);
	if (!metadata) return undefined;
	return {
		imageId: metadata.imageId,
		columns: metadata.columns,
		rows: metadata.rows,
		widthPx: metadata.widthPx,
		heightPx: metadata.heightPx,
	};
}

const KITTY_PLACEMENT_CONTROL_KEYS = new Set([
	"i",
	"p",
	"x",
	"y",
	"w",
	"h",
	"X",
	"Y",
	"c",
	"r",
	"C",
	"U",
	"z",
	"P",
	"Q",
	"H",
	"V",
]);

/** Build a placement-only command for an image line emitted by {@link renderImage}. */
export function getKittyImagePlacement(line: string): KittyImagePlacement | undefined {
	const match = /\x1b_G([^;]*);/.exec(line);
	const metadata = getRegisteredKittyImageMetadata(line);
	if (!match || !metadata) return undefined;

	let commandStart = match.index;
	let commandControls = match[1]!;
	let transmissionEnd: number;
	while (true) {
		const terminator = line.indexOf("\x1b\\", commandStart + KITTY_PREFIX.length);
		if (terminator === -1) return undefined;
		transmissionEnd = terminator + 2;
		if (!/(?:^|,)m=1(?:,|$)/.test(commandControls)) break;
		commandStart = transmissionEnd;
		if (!line.startsWith(KITTY_PREFIX, commandStart)) return undefined;
		const controlsEnd = line.indexOf(";", commandStart + KITTY_PREFIX.length);
		if (controlsEnd === -1) return undefined;
		commandControls = line.slice(commandStart + KITTY_PREFIX.length, controlsEnd);
	}

	const controls = match[1]!
		.split(",")
		.filter((control) => KITTY_PLACEMENT_CONTROL_KEYS.has(control.split("=", 1)[0] ?? ""));
	const sequence = `\x1b_Ga=p,q=2,${controls.join(",")}\x1b\\`;
	return {
		imageId: metadata.imageId,
		transmissionGeneration: metadata.transmissionGeneration,
		transmissionBytes: transmissionEnd - match.index,
		estimatedDecodedBytes: metadata.widthPx * metadata.heightPx * 4,
		sequence,
		replacementLine: `${line.slice(0, match.index)}${sequence}${line.slice(transmissionEnd)}`,
	};
}

export function cropKittyImageLine(line: string, hiddenRows: number, visibleRows: number): string {
	const metadata = getKittyImageMetadata(line);
	const match = /\x1b_G([^;]*);/.exec(line);
	if (!metadata || !match || hiddenRows < 0 || hiddenRows >= metadata.rows || visibleRows <= 0) return line;
	const croppedRows = Math.min(visibleRows, metadata.rows - hiddenRows);
	if (hiddenRows === 0 && croppedRows === metadata.rows) return line;
	const sourceY = Math.floor((metadata.heightPx * hiddenRows) / metadata.rows);
	const sourceEnd = Math.ceil((metadata.heightPx * (hiddenRows + croppedRows)) / metadata.rows);
	const sourceHeight = Math.max(1, Math.min(metadata.heightPx, sourceEnd) - sourceY);
	const controls = match[1]!.split(",").filter((control) => !/^[yhr]=/.test(control));
	controls.push(`y=${sourceY}`, `h=${sourceHeight}`, `r=${croppedRows}`);
	return `${line.slice(0, match.index)}\x1b_G${controls.join(",")};${line.slice(match.index + match[0].length)}`;
}

export function calculateImageCellSize(
	imageDimensions: ImageDimensions,
	maxWidthCells: number,
	maxHeightCells?: number,
	cellDimensions: CellDimensions = { widthPx: 9, heightPx: 18 },
): ImageCellSize {
	const maxWidth = Math.max(1, Math.floor(maxWidthCells));
	const maxHeight = maxHeightCells === undefined ? undefined : Math.max(1, Math.floor(maxHeightCells));
	const imageWidth = Math.max(1, imageDimensions.widthPx);
	const imageHeight = Math.max(1, imageDimensions.heightPx);

	const widthScale = (maxWidth * cellDimensions.widthPx) / imageWidth;
	const heightScale = maxHeight === undefined ? widthScale : (maxHeight * cellDimensions.heightPx) / imageHeight;
	const scale = Math.min(widthScale, heightScale);

	const scaledWidthPx = imageWidth * scale;
	const scaledHeightPx = imageHeight * scale;
	const columns = Math.ceil(scaledWidthPx / cellDimensions.widthPx);
	const rows = Math.ceil(scaledHeightPx / cellDimensions.heightPx);

	return {
		columns: Math.max(1, Math.min(maxWidth, columns)),
		rows: Math.max(1, maxHeight === undefined ? rows : Math.min(maxHeight, rows)),
	};
}

export function calculateImageRows(
	imageDimensions: ImageDimensions,
	targetWidthCells: number,
	cellDimensions: CellDimensions = { widthPx: 9, heightPx: 18 },
): number {
	return calculateImageCellSize(imageDimensions, targetWidthCells, undefined, cellDimensions).rows;
}

/**
 * Decode only the first `byteLength` bytes of a base64 payload. Every
 * dimension header sits at the start of its format, and reading a few header
 * bytes must not decode a multi-megabyte image.
 */
function decodeBase64Prefix(base64Data: string, byteLength: number): Buffer {
	const chars = Math.ceil(byteLength / 3) * 4;
	return Buffer.from(base64Data.slice(0, chars), "base64");
}

export function getPngDimensions(base64Data: string): ImageDimensions | null {
	try {
		const buffer = decodeBase64Prefix(base64Data, 24);

		if (buffer.length < 24) {
			return null;
		}

		if (buffer[0] !== 0x89 || buffer[1] !== 0x50 || buffer[2] !== 0x4e || buffer[3] !== 0x47) {
			return null;
		}

		const width = buffer.readUInt32BE(16);
		const height = buffer.readUInt32BE(20);

		return { widthPx: width, heightPx: height };
	} catch {
		return null;
	}
}

export function getJpegDimensions(base64Data: string): ImageDimensions | null {
	try {
		const head = decodeBase64Prefix(base64Data, 2);
		if (head.length < 2 || head[0] !== 0xff || head[1] !== 0xd8) {
			return null;
		}

		// The SOF marker can sit behind arbitrarily large APP segments (EXIF), so
		// grow the decoded window instead of decoding the whole payload up front.
		const STEP_BYTES = 64 * 1024;
		for (let want = STEP_BYTES; ; want += STEP_BYTES) {
			const buffer = decodeBase64Prefix(base64Data, want);
			const scan = scanJpegSegments(buffer);
			if (scan.kind === "found") return scan.dimensions;
			if (scan.kind === "invalid" || buffer.length < want) return null;
		}
	} catch {
		return null;
	}
}

function scanJpegSegments(
	buffer: Buffer,
): { kind: "found"; dimensions: ImageDimensions } | { kind: "invalid" } | { kind: "need-more" } {
	let offset = 2;
	while (offset < buffer.length - 9) {
		if (buffer[offset] !== 0xff) {
			offset++;
			continue;
		}

		const marker = buffer[offset + 1]!;

		if (marker >= 0xc0 && marker <= 0xc2) {
			return {
				kind: "found",
				dimensions: {
					heightPx: buffer.readUInt16BE(offset + 5),
					widthPx: buffer.readUInt16BE(offset + 7),
				},
			};
		}

		if (offset + 3 >= buffer.length) {
			return { kind: "need-more" };
		}
		const length = buffer.readUInt16BE(offset + 2);
		if (length < 2) {
			return { kind: "invalid" };
		}
		offset += 2 + length;
	}
	return { kind: "need-more" };
}

export function getGifDimensions(base64Data: string): ImageDimensions | null {
	try {
		const buffer = decodeBase64Prefix(base64Data, 10);

		if (buffer.length < 10) {
			return null;
		}

		const sig = buffer.slice(0, 6).toString("ascii");
		if (sig !== "GIF87a" && sig !== "GIF89a") {
			return null;
		}

		const width = buffer.readUInt16LE(6);
		const height = buffer.readUInt16LE(8);

		return { widthPx: width, heightPx: height };
	} catch {
		return null;
	}
}

export function getWebpDimensions(base64Data: string): ImageDimensions | null {
	try {
		const buffer = decodeBase64Prefix(base64Data, 30);

		if (buffer.length < 30) {
			return null;
		}

		const riff = buffer.slice(0, 4).toString("ascii");
		const webp = buffer.slice(8, 12).toString("ascii");
		if (riff !== "RIFF" || webp !== "WEBP") {
			return null;
		}

		const chunk = buffer.slice(12, 16).toString("ascii");
		if (chunk === "VP8 ") {
			if (buffer.length < 30) return null;
			const width = buffer.readUInt16LE(26) & 0x3fff;
			const height = buffer.readUInt16LE(28) & 0x3fff;
			return { widthPx: width, heightPx: height };
		} else if (chunk === "VP8L") {
			if (buffer.length < 25) return null;
			const bits = buffer.readUInt32LE(21);
			const width = (bits & 0x3fff) + 1;
			const height = ((bits >> 14) & 0x3fff) + 1;
			return { widthPx: width, heightPx: height };
		} else if (chunk === "VP8X") {
			if (buffer.length < 30) return null;
			const width = (buffer[24]! | (buffer[25]! << 8) | (buffer[26]! << 16)) + 1;
			const height = (buffer[27]! | (buffer[28]! << 8) | (buffer[29]! << 16)) + 1;
			return { widthPx: width, heightPx: height };
		}

		return null;
	} catch {
		return null;
	}
}

/**
 * Converts base64 image data to base64 PNG data, or returns null if it cannot.
 * Called synchronously during rendering.
 */
export type ImageTranscoder = (base64Data: string, mimeType: string) => string | null;

let imageTranscoder: ImageTranscoder | undefined;
// Backstop for callers that recreate images. Keyed by source data, least recently used first.
const pngCache = new Map<string, string | null>();

/**
 * Register the converter used for non-PNG images on Kitty-protocol terminals, which only accept PNG.
 * Without one, such images render as text fallbacks.
 */
export function setImageTranscoder(transcoder: ImageTranscoder | undefined): void {
	imageTranscoder = transcoder;
	pngCache.clear();
}

export interface DecodedImageAsset {
	readonly pixels: Uint8Array;
	readonly widthPx: number;
	readonly heightPx: number;
	readonly pngBase64?: string;
}

export type AsyncImageDecoder = (
	base64Data: string,
	mimeType: string,
	needPng: boolean,
) => Promise<DecodedImageAsset | null>;

let asyncImageDecoder: AsyncImageDecoder | undefined;
const asyncImageCache = new Map<string, Promise<DecodedImageAsset | null>>();

/**
 * Register an asynchronous decoder (e.g. backed by Jimp) so DOM images can
 * decode RGBA pixels for Sixel and transcode non-PNG payloads for Kitty
 * without blocking the event loop.
 */
export function setAsyncImageDecoder(decoder: AsyncImageDecoder | undefined): void {
	asyncImageDecoder = decoder;
	asyncImageCache.clear();
}

export function decodeImageAsync(
	base64Data: string,
	mimeType: string,
	needPng = false,
): Promise<DecodedImageAsset | null> | null {
	if (!asyncImageDecoder) return null;
	const key = `${needPng ? "p" : "r"}:${mimeType}:${base64Data.length}:${base64Data.slice(0, 32)}:${base64Data.slice(-32)}`;
	const cached = asyncImageCache.get(key);
	if (cached !== undefined) {
		asyncImageCache.delete(key);
		asyncImageCache.set(key, cached);
		return cached;
	}
	const promise = asyncImageDecoder(base64Data, mimeType, needPng).then(
		(asset) => {
			if (asset === null) asyncImageCache.delete(key);
			return asset;
		},
		() => {
			asyncImageCache.delete(key);
			return null;
		},
	);
	asyncImageCache.set(key, promise);
	if (asyncImageCache.size > 16) {
		const oldest = asyncImageCache.keys().next().value;
		if (oldest !== undefined) asyncImageCache.delete(oldest);
	}
	return promise;
}

export function transcodeToPng(base64Data: string, mimeType: string): string | null {
	if (!imageTranscoder) return null;
	const cached = pngCache.get(base64Data);
	const png = cached === undefined ? imageTranscoder(base64Data, mimeType) : cached;
	pngCache.delete(base64Data);
	pngCache.set(base64Data, png);
	if (pngCache.size > 32) pngCache.delete(pngCache.keys().next().value!);
	return png;
}

export function getImageDimensions(base64Data: string, mimeType: string): ImageDimensions | null {
	if (mimeType === "image/png") {
		return getPngDimensions(base64Data);
	}
	if (mimeType === "image/jpeg") {
		return getJpegDimensions(base64Data);
	}
	if (mimeType === "image/gif") {
		return getGifDimensions(base64Data);
	}
	if (mimeType === "image/webp") {
		return getWebpDimensions(base64Data);
	}
	return null;
}

export interface SixelEncodeOptions {
	maxWidthCells?: number;
	maxHeightCells?: number;
}

const SIXEL_CUBE_STEP = 51;
const SIXEL_GRAY_BASE = 8;
const SIXEL_GRAY_STEP = 10;

/**
 * Quantize an RGB triple to the fixed 240-color sixel palette
 * (6x6x6 RGB cube + 24-step grayscale ramp), returning the palette index.
 */
function quantizeSixelColor(r: number, g: number, b: number): number {
	const ri = Math.min(5, Math.round((r / 255) * 5));
	const gi = Math.min(5, Math.round((g / 255) * 5));
	const bi = Math.min(5, Math.round((b / 255) * 5));
	const cubeIndex = 36 * ri + 6 * gi + bi;
	const cubeR = ri * SIXEL_CUBE_STEP;
	const cubeG = gi * SIXEL_CUBE_STEP;
	const cubeB = bi * SIXEL_CUBE_STEP;
	const cubeDist = (r - cubeR) ** 2 + (g - cubeG) ** 2 + (b - cubeB) ** 2;

	const lum = 0.299 * r + 0.587 * g + 0.114 * b;
	const grayStep = Math.max(0, Math.min(23, Math.round((lum - SIXEL_GRAY_BASE) / SIXEL_GRAY_STEP)));
	const gray = SIXEL_GRAY_BASE + grayStep * SIXEL_GRAY_STEP;
	const grayDist = (r - gray) ** 2 + (g - gray) ** 2 + (b - gray) ** 2;

	return grayDist < cubeDist ? 216 + grayStep : cubeIndex;
}

/** Sixel palette color values are 0-100 percentages, not 0-255. */
function sixelPercent(value: number): number {
	return Math.round((value / 255) * 100);
}

function sixelPaletteEntry(index: number): string {
	if (index < 216) {
		const r = Math.floor(index / 36);
		const g = Math.floor((index % 36) / 6);
		const b = index % 6;
		return `#${index};2;${r * 20};${g * 20};${b * 20}`;
	}
	const v = sixelPercent(SIXEL_GRAY_BASE + (index - 216) * SIXEL_GRAY_STEP);
	return `#${index};2;${v};${v};${v}`;
}

function appendSixelRun(parts: string[], charCode: number, count: number): void {
	if (count <= 0) return;
	const ch = String.fromCharCode(charCode);
	if (count >= 4) {
		parts.push(`!${count}${ch}`);
	} else {
		parts.push(ch.repeat(count));
	}
}

/**
 * Encode RGBA8888 pixels as a sixel graphics sequence.
 *
 * The image is downscaled (nearest-neighbor) to fit `maxWidthCells` /
 * `maxHeightCells` terminal cells using the current cell dimensions, then
 * quantized to the fixed 240-color palette. Only colors actually used are
 * emitted, transparent pixels (`alpha < 128`) are left unset so the terminal
 * background shows through, and horizontal runs are RLE-compressed.
 */
export function encodeSixel(
	pixels: Uint8Array,
	widthPx: number,
	heightPx: number,
	options: SixelEncodeOptions = {},
): string {
	const cell = getCellDimensions();
	const size = calculateImageCellSize({ widthPx, heightPx }, options.maxWidthCells ?? 80, options.maxHeightCells, cell);
	const targetW = Math.max(1, size.columns * cell.widthPx);
	// Round down to a whole number of sixel rows so the terminal advances
	// exactly `size.rows` text rows, which is what the caller reserved.
	const targetH = Math.max(6, Math.floor((size.rows * cell.heightPx) / 6) * 6);
	const bands = targetH / 6;

	const usedColors = new Set<number>();
	const bandData: Array<{ colors: Int16Array; present: Set<number> }> = [];
	for (let band = 0; band < bands; band++) {
		const colors = new Int16Array(targetW * 6);
		colors.fill(-1);
		const present = new Set<number>();
		for (let tx = 0; tx < targetW; tx++) {
			const sx = Math.min(widthPx - 1, Math.floor((tx * widthPx) / targetW));
			for (let bit = 0; bit < 6; bit++) {
				const ty = band * 6 + bit;
				if (ty >= targetH) continue;
				const sy = Math.min(heightPx - 1, Math.floor((ty * heightPx) / targetH));
				const offset = (sy * widthPx + sx) * 4;
				const alpha = pixels[offset + 3] ?? 255;
				if (alpha < 128) continue;
				const color = quantizeSixelColor(pixels[offset] ?? 0, pixels[offset + 1] ?? 0, pixels[offset + 2] ?? 0);
				colors[tx * 6 + bit] = color;
				present.add(color);
				usedColors.add(color);
			}
		}
		bandData.push({ colors, present });
	}

	const paletteParts: string[] = [];
	for (const idx of Array.from(usedColors).sort((a, b) => a - b)) {
		paletteParts.push(sixelPaletteEntry(idx));
	}

	// P2=1 asks for a transparent background and the raster attributes declare a
	// 1:1 pixel aspect plus target pixel width and height.
	const parts: string[] = ["\x1bP0;1q", `"1;1;${targetW};${targetH}`, paletteParts.join("")];
	for (let band = 0; band < bands; band++) {
		if (band > 0) parts.push("-");
		const { colors, present } = bandData[band]!;
		let firstColor = true;
		for (const color of present) {
			if (!firstColor) parts.push("$");
			firstColor = false;
			parts.push(`#${color}`);
			let prevCode = -1;
			let runLength = 0;
			let lastNonZero = -1;
			for (let tx = 0; tx < targetW; tx++) {
				let bits = 0;
				const base = tx * 6;
				for (let bit = 0; bit < 6; bit++) {
					if (colors[base + bit] === color) bits |= 1 << bit;
				}
				if (bits !== 0) lastNonZero = tx;
			}
			for (let tx = 0; tx <= lastNonZero; tx++) {
				let bits = 0;
				const base = tx * 6;
				for (let bit = 0; bit < 6; bit++) {
					if (colors[base + bit] === color) bits |= 1 << bit;
				}
				const code = 63 + bits;
				if (code === prevCode) {
					runLength += 1;
				} else {
					appendSixelRun(parts, prevCode, runLength);
					prevCode = code;
					runLength = 1;
				}
			}
			appendSixelRun(parts, prevCode, runLength);
		}
	}
	parts.push("\x1b\\");
	return parts.join("");
}

/**
 * Encode RGBA8888 pixels as truecolor Unicode upper half-block (`▀`) lines for
 * terminals without Kitty, iTerm2, or Sixel graphics support.
 */
export function encodeHalfBlocks(
	pixels: Uint8Array,
	widthPx: number,
	heightPx: number,
	options: SixelEncodeOptions = {},
): string[] {
	const cell = getCellDimensions();
	const size = calculateImageCellSize({ widthPx, heightPx }, options.maxWidthCells ?? 60, options.maxHeightCells, cell);
	const cols = Math.max(1, size.columns);
	const rows = Math.max(1, size.rows);
	const lines: string[] = [];
	for (let r = 0; r < rows; r++) {
		const topY = Math.min(heightPx - 1, Math.floor(((r * 2) * heightPx) / (rows * 2)));
		const botY = Math.min(heightPx - 1, Math.floor(((r * 2 + 1) * heightPx) / (rows * 2)));
		let line = "";
		for (let c = 0; c < cols; c++) {
			const sx = Math.min(widthPx - 1, Math.floor((c * widthPx) / cols));
			const ti = (topY * widthPx + sx) * 4;
			const bi = (botY * widthPx + sx) * 4;
			const ta = pixels[ti + 3] ?? 255;
			const ba = pixels[bi + 3] ?? 255;
			if (ta < 128 && ba < 128) {
				line += "\x1b[0m ";
				continue;
			}
			if (ta >= 128 && ba >= 128) {
				line += `\x1b[38;2;${pixels[ti] ?? 0};${pixels[ti + 1] ?? 0};${pixels[ti + 2] ?? 0};48;2;${pixels[bi] ?? 0};${pixels[bi + 1] ?? 0};${pixels[bi + 2] ?? 0}m▀`;
			} else if (ta >= 128) {
				line += `\x1b[38;2;${pixels[ti] ?? 0};${pixels[ti + 1] ?? 0};${pixels[ti + 2] ?? 0};49m▀`;
			} else {
				line += `\x1b[38;2;${pixels[bi] ?? 0};${pixels[bi + 1] ?? 0};${pixels[bi + 2] ?? 0};49m▄`;
			}
		}
		lines.push(`${line}\x1b[0m`);
	}
	return lines;
}

export function renderImage(
	base64Data: string,
	imageDimensions: ImageDimensions,
	options: ImageRenderOptions = {},
): { sequence: string; columns: number; rows: number; imageId?: number } | null {
	const caps = getCapabilities();

	if (!caps.images) {
		return null;
	}

	const maxWidth = options.maxWidthCells ?? 80;
	const size = calculateImageCellSize(imageDimensions, maxWidth, options.maxHeightCells, getCellDimensions());

	if (caps.images === "kitty") {
		if (options.imageId !== undefined) {
			registerKittyImageMetadata({
				imageId: options.imageId,
				columns: size.columns,
				rows: size.rows,
				widthPx: imageDimensions.widthPx,
				heightPx: imageDimensions.heightPx,
			});
		}
		const sequence = encodeKitty(base64Data, {
			columns: size.columns,
			rows: size.rows,
			imageId: options.imageId,
			moveCursor: options.moveCursor,
		});
		return { sequence, columns: size.columns, rows: size.rows, imageId: options.imageId };
	}

	if (caps.images === "iterm2") {
		const sequence = encodeITerm2(base64Data, {
			width: size.columns,
			height: size.rows,
			preserveAspectRatio: options.preserveAspectRatio ?? true,
		});
		return { sequence, columns: size.columns, rows: size.rows };
	}

	return null;
}

/** Longest URL that is made an OSC 8 link. Real links are far shorter. */
export const MAX_HYPERLINK_URL_LENGTH = 8192;

/**
 * Wrap text in an OSC 8 hyperlink sequence.
 * The text is rendered as a clickable hyperlink in terminals that support OSC 8
 * (Ghostty, Kitty, WezTerm, iTerm2, VSCode, and others).
 * In terminals that do not support OSC 8, the escape sequences are ignored
 * and only the plain text is displayed.
 *
 * URLs longer than {@link MAX_HYPERLINK_URL_LENGTH} are not linked: wrapping re-opens the link on
 * every line with the full URL, so a multi-megabyte URL would grow memory quadratically.
 *
 * @param text - The visible text to display
 * @param url - The URL to link to
 */
export function hyperlink(text: string, url: string): string {
	if (url.length > MAX_HYPERLINK_URL_LENGTH) {
		return text;
	}
	// The URL lands inside the OSC 8 payload: a control byte there (BEL, ESC,
	// CR) would close the sequence early and let the text emit a sequence of
	// its own. Sanitizing keeps the link clickable with a mangled URL rather
	// than turning model output into terminal input.
	return `\x1b]8;;${sanitizeTerminalPayload(url)}\x1b\\${text}\x1b]8;;\x1b\\`;
}

/** Shorten home-prefixed absolute paths to ~/... for compact display. */
function shortenImagePath(filename: string): string {
	const home = homedir();
	if (home && (filename === home || filename.startsWith(`${home}/`) || filename.startsWith(`${home}\\`))) {
		return `~${filename.slice(home.length)}`;
	}
	return filename;
}

/**
 * Text fallback when the terminal cannot render inline images.
 * Absolute paths are shown shortened (~/...) and, when OSC 8 hyperlinks are
 * available, linked to file:// so the full path remains openable.
 */
export function imageFallback(mimeType: string, dimensions?: ImageDimensions, filename?: string): string {
	const parts: string[] = [];
	if (filename) {
		const display = shortenImagePath(filename);
		if (getCapabilities().hyperlinks && isAbsolute(filename)) {
			parts.push(hyperlink(display, pathToFileURL(filename).href));
		} else {
			parts.push(display);
		}
	}
	parts.push(`[${mimeType}]`);
	if (dimensions) parts.push(`${dimensions.widthPx}x${dimensions.heightPx}`);
	return `[Image: ${parts.join(" ")}]`;
}
