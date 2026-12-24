import assert from "node:assert";
import { expect, describe, it } from "bun:test";
import {
	type Component,
	parseOsc11BackgroundColor,
	parseOscColorResponse,
	type TerminalColors,
	parseTerminalColorSchemeReport,
	type Terminal,
	type TUI,
	TuiMainScreen,
} from "../src/index.ts";

class TestTerminal implements Terminal {
	private inputHandler?: (data: string) => void;
	private resizeHandler?: () => void;
	private readonly columnCount: number;
	private readonly rowCount: number;
	readonly writes: string[] = [];

	constructor(columnCount = 80, rowCount = 24) {
		this.columnCount = columnCount;
		this.rowCount = rowCount;
	}

	start(onInput: (data: string) => void, onResize: () => void): void {
		this.inputHandler = onInput;
		this.resizeHandler = onResize;
	}

	stop(): void {
		this.inputHandler = undefined;
		this.resizeHandler = undefined;
	}

	async drainInput(_maxMs?: number, _idleMs?: number): Promise<void> {}

	write(data: string): void {
		this.writes.push(data);
	}

	get columns(): number {
		return this.columnCount;
	}

	get rows(): number {
		return this.rowCount;
	}

	get kittyProtocolActive(): boolean {
		return false;
	}

	moveBy(_lines: number): void {}

	hideCursor(): void {}

	showCursor(): void {}

	clearLine(): void {}

	clearFromCursor(): void {}

	clearScreen(): void {}

	setTitle(_title: string): void {}

	setProgress(_active: boolean): void {}

	sendInput(data: string): void {
		this.inputHandler?.(data);
	}

	sendResize(): void {
		this.resizeHandler?.();
	}
}

class InputRecorder implements Component {
	readonly inputs: string[] = [];

	render(_width: number): string[] {
		return [];
	}

	handleInput(data: string): void {
		this.inputs.push(data);
	}

	invalidate(): void {}
}

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

describe("parseOsc11BackgroundColor", () => {
	it("parses 16-bit OSC 11 rgb responses", () => {
		expect(parseOsc11BackgroundColor("\x1b]11;rgb:0000/8000/ffff\x07")).toStrictEqual({
			r: 0,
			g: 128,
			b: 255,
		});
	});

	it("parses OSC 11 hex responses", () => {
		expect(parseOsc11BackgroundColor("\x1b]11;#ffffff\x1b\\")).toStrictEqual({ r: 255, g: 255, b: 255 });
		expect(parseOsc11BackgroundColor("\x1b]11;#000000\x07")).toStrictEqual({ r: 0, g: 0, b: 0 });
	});

	it("rejects non-strict OSC 11 responses", () => {
		expect(parseOsc11BackgroundColor(`x\x1b]11;#ffffff\x07`)).toBe(undefined);
		expect(parseOsc11BackgroundColor("\x1b]10;#ffffff\x07")).toBe(undefined);
		expect(parseOsc11BackgroundColor("\x1b]11;#ffffff\x07x")).toBe(undefined);
	});
});

describe("parseTerminalColorSchemeReport", () => {
	it("parses color scheme reports", () => {
		expect(parseTerminalColorSchemeReport("\x1b[?997;1n")).toBe("dark");
		expect(parseTerminalColorSchemeReport("\x1b[?997;2n")).toBe("light");
		expect(parseTerminalColorSchemeReport("\x1b[?997;2n\x1b[?997;1n\x1b[?997;1n")).toBe("dark");
		expect(parseTerminalColorSchemeReport("\x1b[?997;1n\x1b[?997;2n\x1b[?997;2n")).toBe("light");
		expect(parseTerminalColorSchemeReport("\x1b[?997;3n")).toBe(undefined);
		expect(parseTerminalColorSchemeReport("\x1b[?996n")).toBe(undefined);
		expect(parseTerminalColorSchemeReport("x\x1b[?997;1n")).toBe(undefined);
	});
});

describe("TUI.queryTerminalBackgroundColor", () => {
	it("writes OSC 11 query and resolves with the parsed RGB reply", async () => {
		const terminal = new TestTerminal();
		const tui: TUI = new TuiMainScreen(terminal);
		tui.start();
		try {
			const query = tui.queryTerminalBackgroundColor({ timeoutMs: 1000 });
			expect(terminal.writes.includes("\x1b]11;?\x07")).toBeTruthy();

			terminal.sendInput("\x1b]11;#ffffff\x07");

			expect(await query).toStrictEqual({ r: 255, g: 255, b: 255 });
		} finally {
			tui.stop();
		}
	});

	it("consumes OSC 11 replies before input listeners and focused component dispatch", async () => {
		const terminal = new TestTerminal();
		const tui: TUI = new TuiMainScreen(terminal);
		const component = new InputRecorder();
		const listenerInputs: string[] = [];
		tui.addChild(component);
		tui.setFocus(component);
		tui.addInputListener((data) => {
			listenerInputs.push(data);
			return undefined;
		});
		tui.start();
		try {
			const query = tui.queryTerminalBackgroundColor({ timeoutMs: 1000 });

			terminal.sendInput("\x1b]11;#000000\x07");

			expect(await query).toStrictEqual({ r: 0, g: 0, b: 0 });
			expect(listenerInputs).toStrictEqual([]);
			expect(component.inputs).toStrictEqual([]);
		} finally {
			tui.stop();
		}
	});

	it("consumes unparseable strict OSC 11 replies and resolves undefined", async () => {
		const terminal = new TestTerminal();
		const tui: TUI = new TuiMainScreen(terminal);
		const component = new InputRecorder();
		const listenerInputs: string[] = [];
		tui.addChild(component);
		tui.setFocus(component);
		tui.addInputListener((data) => {
			listenerInputs.push(data);
			return undefined;
		});
		tui.start();
		try {
			const query = tui.queryTerminalBackgroundColor({ timeoutMs: 1000 });

			terminal.sendInput("\x1b]11;not-a-color\x07");

			expect(await query).toBe(undefined);
			expect(listenerInputs).toStrictEqual([]);
			expect(component.inputs).toStrictEqual([]);
		} finally {
			tui.stop();
		}
	});

	it("dispatches non-matching input normally while waiting for an OSC 11 reply", async () => {
		const terminal = new TestTerminal();
		const tui: TUI = new TuiMainScreen(terminal);
		const component = new InputRecorder();
		const listenerInputs: string[] = [];
		tui.addChild(component);
		tui.setFocus(component);
		tui.addInputListener((data) => {
			listenerInputs.push(data);
			return undefined;
		});
		tui.start();
		try {
			let settled = false;
			const query = tui.queryTerminalBackgroundColor({ timeoutMs: 1000 }).then((rgb) => {
				settled = true;
				return rgb;
			});

			terminal.sendInput("x");
			await Promise.resolve();

			expect(settled).toBe(false);
			expect(listenerInputs).toStrictEqual(["x"]);
			expect(component.inputs).toStrictEqual(["x"]);

			terminal.sendInput("\x1b]11;#ffffff\x07");
			expect(await query).toStrictEqual({ r: 255, g: 255, b: 255 });
		} finally {
			tui.stop();
		}
	});

	it("keeps consuming a late OSC 11 reply after timeout", async () => {
		const terminal = new TestTerminal();
		const tui: TUI = new TuiMainScreen(terminal);
		const component = new InputRecorder();
		const listenerInputs: string[] = [];
		tui.addChild(component);
		tui.setFocus(component);
		tui.addInputListener((data) => {
			listenerInputs.push(data);
			return undefined;
		});
		tui.start();
		try {
			const query = tui.queryTerminalBackgroundColor({ timeoutMs: 1 });
			await wait(5);

			expect(await query).toBe(undefined);

			terminal.sendInput("\x1b]11;#ffffff\x07");

			expect(listenerInputs).toStrictEqual([]);
			expect(component.inputs).toStrictEqual([]);
		} finally {
			tui.stop();
		}
	});

	it("does not let an expired query swallow the reply of a later query", async () => {
		const terminal = new TestTerminal();
		const tui: TUI = new TuiMainScreen(terminal);
		tui.start();
		try {
			// The terminal never answers this one, so it expires with its slot still queued.
			const expired = tui.queryTerminalBackgroundColor({ timeoutMs: 1 });
			await wait(5);
			expect(await expired).toBe(undefined);

			const next = tui.queryTerminalBackgroundColor({ timeoutMs: 1000 });
			terminal.sendInput("\x1b]11;#ffffff\x07");

			expect(await next).toStrictEqual({ r: 255, g: 255, b: 255 });
		} finally {
			tui.stop();
		}
	});

	it("settles pending queries and clears the queue on stop", async () => {
		const terminal = new TestTerminal();
		const tui: TUI = new TuiMainScreen(terminal);
		tui.start();

		const query = tui.queryTerminalBackgroundColor({ timeoutMs: 60_000 });
		tui.stop();

		expect(await query).toBe(undefined);
	});

});


describe("parseOscColorResponse", () => {
	it("parses OSC 10, 11, and 4 replies", () => {
		assert.deepStrictEqual(parseOscColorResponse("\x1b]10;rgb:ffff/ffff/ffff\x07"), {
			target: "foreground",
			rgb: { r: 255, g: 255, b: 255 },
		});
		assert.deepStrictEqual(parseOscColorResponse("\x1b]4;13;#ff0080\x1b\\"), {
			target: 13,
			rgb: { r: 255, g: 0, b: 128 },
		});
		assert.deepStrictEqual(parseOscColorResponse("\x1b]4;1;bogus\x07"), { target: 1, rgb: undefined });
		assert.strictEqual(parseOscColorResponse("\x1b]12;#ffffff\x07"), undefined);
	});
});

const PALETTE_REPLIES = Array.from({ length: 16 }, (_, index) => `\x1b]4;${index};#000000\x07`);
const DA1 = "\x1b[?62;22c";
const BLACK = { r: 0, g: 0, b: 0 };
const WHITE = { r: 255, g: 255, b: 255 };

function setup(): { terminal: TestTerminal; tui: TUI; component: InputRecorder } {
	const terminal = new TestTerminal();
	const tui: TUI = new TuiMainScreen(terminal);
	const component = new InputRecorder();
	tui.addChild(component);
	tui.setFocus(component);
	tui.start();
	return { terminal, tui, component };
}

describe("TUI.queryTerminalColors", () => {
	it("queries all colors in one write and consumes the replies", async () => {
		const { terminal, tui, component } = setup();
		try {
			const query = tui.queryTerminalColors({ timeoutMs: 1000 });
			const written = terminal.writes.at(-1) ?? "";
			assert.ok(written.startsWith("\x1b]10;?\x07\x1b]11;?\x07\x1b]4;0;?\x07") && written.endsWith("\x1b[c"));

			terminal.sendInput("x");
			terminal.sendInput("\x1b]10;#ffffff\x07");
			terminal.sendInput("\x1b]11;rgb:0000/0000/0000\x1b\\");
			for (const reply of PALETTE_REPLIES) terminal.sendInput(reply);
			assert.deepStrictEqual(await query, {
				foreground: WHITE,
				background: BLACK,
				palette: Array.from({ length: 16 }, () => BLACK),
			});
			terminal.sendInput(DA1);
			assert.deepStrictEqual(component.inputs, ["x"]);
		} finally {
			tui.stop();
		}
	});

	it("resolves on DA1 with the replies that arrived, in query order", async () => {
		const { terminal, tui } = setup();
		try {
			const first = tui.queryTerminalColors({ timeoutMs: 1000 });
			const second = tui.queryTerminalColors({ timeoutMs: 1000 });
			terminal.sendInput("\x1b]11;#000000\x07");
			for (const reply of PALETTE_REPLIES.slice(0, 8)) terminal.sendInput(reply);
			terminal.sendInput(DA1);
			terminal.sendInput(DA1);

			expect(await first).toStrictEqual({ foreground: undefined, background: BLACK, palette: undefined });
			assert.deepStrictEqual(await second, { foreground: undefined, background: undefined, palette: undefined });
		} finally {
			tui.stop();
		}
	});

	it("reports late replies after a timeout and consumes them until DA1", async () => {
		const { terminal, tui, component } = setup();
		try {
			const late: TerminalColors[] = [];
			const query = tui.queryTerminalColors({ timeoutMs: 1, onLateReply: (colors) => late.push(colors) });
			await wait(5);
			assert.strictEqual((await query).background, undefined);

			terminal.sendInput("\x1b]11;#ffffff\x07");
			terminal.sendInput(DA1);
			assert.deepStrictEqual(late, [{ foreground: undefined, background: WHITE, palette: undefined }]);
			assert.deepStrictEqual(component.inputs, []);

			terminal.sendInput("\x1b]11;#ffffff\x07");
			assert.deepStrictEqual(component.inputs, ["\x1b]11;#ffffff\x07"]);
		} finally {
			tui.stop();
		}
	});

	it("gives a later query its own colors when the terminal never answers DA1", async () => {
		const { terminal, tui } = setup();
		try {
			const first = tui.queryTerminalColors({ timeoutMs: 1 });
			terminal.sendInput("\x1b]11;#000000\x07");
			expect(await first).toStrictEqual({ foreground: undefined, background: BLACK, palette: undefined });

			const second = tui.queryTerminalColors({ timeoutMs: 1 });
			terminal.sendInput("\x1b]11;#ffffff\x07");
			expect(await second).toStrictEqual({ foreground: undefined, background: WHITE, palette: undefined });
		} finally {
			tui.stop();
		}
	});
});
