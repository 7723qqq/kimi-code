import { describe, expect, it } from "bun:test";
import { StdinBuffer, type StdinBufferTimerHandle, type StdinBufferTimers } from "../src/stdin-buffer.ts";

function manualTimers() {
	const pending = new Map<number, { callback: () => void; delayMs: number }>();
	let nextId = 1;
	const timers: StdinBufferTimers = {
		setTimeout(callback, delayMs) {
			const id = nextId++;
			pending.set(id, { callback, delayMs });
			const handle: StdinBufferTimerHandle = { unref() { return undefined; } };
			(handle as { id?: number }).id = id;
			return handle;
		},
		clearTimeout(handle) {
			const id = (handle as { id?: number }).id;
			if (id !== undefined) pending.delete(id);
		},
	};
	return {
		timers,
		pending,
		fireAll() {
			const entries = [...pending.values()];
			pending.clear();
			for (const { callback } of entries) callback();
		},
	};
}

function setup() {
	const clock = manualTimers();
	const buffer = new StdinBuffer({ timeout: 50, escapeTimeout: 10, timers: clock.timers });
	const sequences: string[] = [];
	buffer.on("data", (sequence) => sequences.push(sequence));
	return { buffer, sequences, ...clock };
}

const reports = [
	{ name: "cell size reply", report: "\x1b[6;16;8t", header: "\x1b[6;16;" },
	{ name: "Kitty key release", report: "\x1b[116;1:3u", header: "\x1b[116;1:" },
	{ name: "SGR wheel press", report: "\x1b[<65;48;39M", header: "\x1b[<65;" },
	{ name: "SGR wheel release", report: "\x1b[<65;48;39m", header: "\x1b[<65;" },
];

describe("StdinBuffer delayed CSI report tails", () => {
	for (const { name, report, header } of reports) {
		it(`keeps a ${name} whole when it splits after its header past the timeout`, () => {
			for (let split = header.length; split < report.length; split++) {
				const { buffer, sequences, pending } = setup();
				buffer.process(report.slice(0, split));
				expect(pending.size).toBe(0);
				buffer.process(report.slice(split));
				expect(sequences).toEqual([report]);
				expect(pending.size).toBe(0);
				buffer.destroy();
			}
		});
	}

	it("reassembles a cell size reply arriving in several delayed chunks", () => {
		const { buffer, sequences, pending } = setup();
		buffer.process("\x1b[6;16;");
		buffer.process("8");
		buffer.process("t");
		expect(pending.size).toBe(0);
		expect(sequences).toEqual(["\x1b[6;16;8t"]);
		buffer.destroy();
	});

	it("completes a Kitty navigation key release on its final byte", () => {
		const { buffer, sequences } = setup();
		buffer.process("\x1b[6;1:3");
		buffer.process("~");
		expect(sequences).toEqual(["\x1b[6;1:3~"]);
		buffer.destroy();
	});
});

describe("StdinBuffer input after a truncated CSI report", () => {
	const truncatedReports = ["\x1b[6;16;8", "\x1b[116;1:", "\x1b[<65;48;"];

	for (const truncated of truncatedReports) {
		it(`delivers letters typed after ${JSON.stringify(truncated)} without swallowing them`, () => {
			const { buffer, sequences } = setup();
			buffer.process(truncated);
			buffer.process("hello");
			expect(sequences.join("")).toBe("hello");
			buffer.destroy();
		});

		it(`delivers Backspace, Enter, and Ctrl+C after ${JSON.stringify(truncated)}`, () => {
			const { buffer, sequences } = setup();
			buffer.process(truncated);
			buffer.process("\x7f\r\x03");
			expect(sequences).toEqual(["\x7f", "\r", "\x03"]);
			buffer.destroy();
		});

		it(`delivers a lone Escape after the escape timeout after ${JSON.stringify(truncated)}`, () => {
			const { buffer, sequences, fireAll } = setup();
			buffer.process(truncated);
			buffer.process("\x1b");
			fireAll();
			expect(sequences).toEqual(["\x1b"]);
			buffer.process("x");
			expect(sequences).toEqual(["\x1b", "x"]);
			buffer.destroy();
		});

		it(`delivers Page Up and arrow keys whole after ${JSON.stringify(truncated)}`, () => {
			for (const key of ["\x1b[5~", "\x1b[A", "\x1b[1;5A"]) {
				const { buffer, sequences } = setup();
				buffer.process(truncated);
				buffer.process(key);
				expect(sequences).toEqual([key]);
				buffer.destroy();
			}
		});

		it(`drops the report on CAN or SUB and keeps later input after ${JSON.stringify(truncated)}`, () => {
			for (const cancel of ["\x18", "\x1a"]) {
				const { buffer, sequences } = setup();
				buffer.process(truncated);
				buffer.process(`${cancel}ok`);
				expect(sequences).toEqual(["o", "k"]);
				buffer.destroy();
			}
		});
	}
});

describe("StdinBuffer legacy Alt+[ followed by fast typing", () => {
	it("keeps text typed after ESC [ 6 on the sequence timeout", () => {
		const { buffer, sequences, fireAll, pending } = setup();
		buffer.process("\x1b[6");
		expect(pending.size).toBe(1);
		fireAll();
		buffer.process("hello");
		expect(sequences.join("").endsWith("hello")).toBe(true);
		buffer.destroy();
	});

	it("keeps text typed after ESC [ < 65 on the sequence timeout", () => {
		const { buffer, sequences, fireAll, pending } = setup();
		buffer.process("\x1b[<65");
		expect(pending.size).toBe(1);
		fireAll();
		buffer.process("hello");
		expect(sequences.join("").endsWith("hello")).toBe(true);
		buffer.destroy();
	});
});