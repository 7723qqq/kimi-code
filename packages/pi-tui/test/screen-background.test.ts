import { describe, expect, it } from "bun:test";

import { Text } from "../src/components/text.ts";
import { TuiAltScreen } from "../src/tui-alt-screen.ts";
import { TuiMainScreen } from "../src/tui-main-screen.ts";
import {
	paintScreenLineBackground,
	parseScreenBackground,
	screenBackgroundAnsi,
} from "../src/screen-background.ts";
import { VirtualTerminal } from "./virtual-terminal.ts";

describe("screen background", () => {
	const white = "\x1b[48;2;255;255;255m";

	it("pads lines to width and reapplies the background after resets", () => {
		const painted = paintScreenLineBackground("\x1b[38;2;1;2;3mred\x1b[0m!", 8, white);
		expect(painted).toBe(`${white}\x1b[38;2;1;2;3mred\x1b[0m${white}!    \x1b[49m\x1b[39m`);
	});

	it("paints unstyled text with the theme foreground and reapplies it after resets", () => {
		const ink = "\x1b[38;2;26;26;26m";
		expect(paintScreenLineBackground("plain", 5, "", ink)).toBe(`${ink}plain\x1b[49m\x1b[39m`);
		expect(paintScreenLineBackground(`\x1b[38;2;1;2;3mred\x1b[39m!`, 3, "", ink)).toBe(
			`${ink}\x1b[38;2;1;2;3mred\x1b[39m${ink}!\x1b[49m\x1b[39m`,
		);
	});

	it("parses hex colors and builds ansi for the terminal color mode", () => {
		expect(parseScreenBackground("#0B0E14")).toEqual({ r: 11, g: 14, b: 20 });
		expect(screenBackgroundAnsi(parseScreenBackground("#0B0E14"), "truecolor")).toBe(
			"\x1b[48;2;11;14;20m",
		);
		expect(screenBackgroundAnsi(undefined, "truecolor")).toBe("");
	});

	it("paints the full viewport in the alt-screen renderer", async () => {
		const terminal = new VirtualTerminal(8, 2);
		const tui = new TuiAltScreen(terminal);
		tui.addChild(new Text("hi", 0, 0));
		tui.setScreenBackground("#FFFFFF");
		tui.start();
		await terminal.waitForRender();
		expect(terminal.getCell(0, 0)).toMatchObject({ bgMode: 3, bg: 0xffffff });
		expect(terminal.getCell(7, 1)).toMatchObject({ bgMode: 3, bg: 0xffffff });
		tui.stop();
	});

	it("paints the full viewport in the main-screen renderer", async () => {
		const terminal = new VirtualTerminal(8, 2);
		const tui = new TuiMainScreen(terminal);
		tui.addChild(new Text("hi", 0, 0));
		tui.setScreenBackground("#FFFFFF");
		tui.start();
		await terminal.waitForRender();
		expect(terminal.getCell(7, 0)).toMatchObject({ bgMode: 3, bg: 0xffffff });
		tui.stop();
	});

});
