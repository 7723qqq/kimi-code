import { expect, describe, it, jest } from "bun:test";
import type { Terminal } from "../src/terminal.ts";
import { TuiAltScreen } from "../src/tui-alt-screen.ts";

class RecordingTerminal implements Terminal {
	readonly events: Array<{ type: "write"; data: string } | { type: "start" } | { type: "stop" }> = [];
	readonly columns = 80;
	readonly rows = 24;
	readonly kittyProtocolActive = true;

	start(_onInput: (data: string) => void, _onResize: () => void): void {
		this.events.push({ type: "start" });
	}

	write(data: string): void {
		this.events.push({ type: "write", data });
	}

	stop(): void {
		this.events.push({ type: "stop" });
	}

	async drainInput(): Promise<void> {}
	moveBy(): void {}
	hideCursor(): void {}
	showCursor(): void {}
	clearLine(): void {}
	clearFromCursor(): void {}
	clearScreen(): void {}
	setTitle(): void {}
	setProgress(): void {}
}

function withPlatform<T>(platform: NodeJS.Platform, run: () => T): T {
	const descriptor = Object.getOwnPropertyDescriptor(process, "platform");
	expect(descriptor).toBeDefined();
	Object.defineProperty(process, "platform", { configurable: true, value: platform });
	try {
		return run();
	} finally {
		if (descriptor !== undefined) Object.defineProperty(process, "platform", descriptor);
	}
}

function mouseEnableWrites(terminal: RecordingTerminal): string[] {
	return terminal.events
		.filter(
			(event): event is { type: "write"; data: string } =>
				event.type === "write" && event.data.startsWith("\x1b[?1000h"),
		)
		.map((event) => event.data);
}

function indexes(terminal: RecordingTerminal) {
	return {
		start: terminal.events.findIndex((event) => event.type === "start"),
		altScreen: terminal.events.findIndex(
			(event) => event.type === "write" && event.data.includes("\x1b[?1049h"),
		),
		mouse: terminal.events.findIndex(
			(event) => event.type === "write" && event.data.startsWith("\x1b[?1000h"),
		),
	};
}

describe("fullscreen mouse tracking startup", () => {
	it("enables mouse tracking after terminal start", () => {
		const terminal = new RecordingTerminal();
		const tui = new TuiAltScreen(terminal);
		jest.useFakeTimers();
		try {
			withPlatform("darwin", () => {
				tui.start();
				const { start, altScreen, mouse } = indexes(terminal);
				expect(start).toBeGreaterThanOrEqual(0);
				expect(altScreen).toBeGreaterThanOrEqual(0);
				expect(altScreen).toBeLessThan(start);
				expect(mouse).toBeGreaterThan(start);
				expect(mouseEnableWrites(terminal).length).toBe(1);
				jest.advanceTimersByTime(1000);
				expect(mouseEnableWrites(terminal).length).toBe(1);
				tui.stop();

				terminal.events.length = 0;
				tui.start();
				const restarted = indexes(terminal);
				expect(restarted.altScreen).toBeGreaterThanOrEqual(0);
				expect(restarted.altScreen).toBeLessThan(restarted.start);
				expect(restarted.mouse).toBeGreaterThan(restarted.start);
				tui.stop();
			});
		} finally {
			jest.useRealTimers();
		}
	});

	it("retries mouse tracking at 50ms and 200ms on Windows", () => {
		const terminal = new RecordingTerminal();
		const tui = new TuiAltScreen(terminal);
		jest.useFakeTimers();
		try {
			withPlatform("win32", () => {
				tui.start();
				expect(mouseEnableWrites(terminal).length).toBe(1);
				jest.advanceTimersByTime(49);
				expect(mouseEnableWrites(terminal).length).toBe(1);
				jest.advanceTimersByTime(1);
				expect(mouseEnableWrites(terminal).length).toBe(2);
				jest.advanceTimersByTime(150);
				expect(mouseEnableWrites(terminal).length).toBe(3);
				jest.advanceTimersByTime(1000);
				expect(mouseEnableWrites(terminal).length).toBe(3);
				const sequences = mouseEnableWrites(terminal);
				expect(sequences.every((sequence) => sequence === sequences[0])).toBe(true);
				tui.stop();
			});
		} finally {
			jest.useRealTimers();
		}
	});

	it("cancels pending Windows mouse retries on stop and restart", () => {
		const terminal = new RecordingTerminal();
		const tui = new TuiAltScreen(terminal);
		jest.useFakeTimers();
		try {
			withPlatform("win32", () => {
				tui.start();
				jest.advanceTimersByTime(30);
				tui.stop({ preserveScreen: true });
				terminal.events.length = 0;
				jest.advanceTimersByTime(1000);
				expect(mouseEnableWrites(terminal).length).toBe(0);

				terminal.events.length = 0;
				tui.start();
				jest.advanceTimersByTime(50);
				expect(mouseEnableWrites(terminal).length).toBe(2);
				tui.stop();
				terminal.events.length = 0;
				jest.advanceTimersByTime(1000);
				expect(mouseEnableWrites(terminal).length).toBe(0);

				terminal.events.length = 0;
				tui.start();
				jest.advanceTimersByTime(25);
				terminal.events.length = 0;
				tui.start();
				expect(mouseEnableWrites(terminal).length).toBe(1);
				jest.advanceTimersByTime(25);
				expect(mouseEnableWrites(terminal).length).toBe(1);
				jest.advanceTimersByTime(25);
				expect(mouseEnableWrites(terminal).length).toBe(2);
				jest.advanceTimersByTime(150);
				expect(mouseEnableWrites(terminal).length).toBe(3);
				jest.advanceTimersByTime(1000);
				expect(mouseEnableWrites(terminal).length).toBe(3);
				tui.stop();
			});
		} finally {
			jest.useRealTimers();
		}
	});

	it("writes no mouse tracking when mouse is disabled", () => {
		const terminal = new RecordingTerminal();
		const tui = new TuiAltScreen(terminal, undefined, undefined, { mouse: false });
		jest.useFakeTimers();
		try {
			withPlatform("win32", () => {
				tui.start();
				jest.advanceTimersByTime(1000);
				expect(mouseEnableWrites(terminal).length).toBe(0);
				tui.stop();
			});
		} finally {
			jest.useRealTimers();
		}
	});
});