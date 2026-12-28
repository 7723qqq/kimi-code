import { describe, expect, it } from "bun:test";
import { createHash } from "node:crypto";
import {
	formatProgramResume,
	formatProgramResumeClear,
	takeProgramResumeToken,
} from "../src/index.ts";

function decodeOsc7577(sequence: string) {
	const prefix = "\x1b]7577;";
	const suffix = "\x1b\\";
	expect(sequence.startsWith(prefix)).toBe(true);
	expect(sequence.endsWith(suffix)).toBe(true);
	const body = sequence.slice(prefix.length, -suffix.length);
	const fields: Record<string, string> = {};
	for (const part of body.split(":")) {
		const eq = part.indexOf("=");
		expect(eq).toBeGreaterThan(0);
		fields[part.slice(0, eq)] = part.slice(eq + 1);
	}
	return fields;
}

describe("OSC 7577 program resume", () => {
	const sender = { token: "secret-token", pid: 4242, time: 1_700_000_000 };

	it("takes OSC7577_TOKEN out of the environment once", () => {
		const env: NodeJS.ProcessEnv = { OSC7577_TOKEN: "abc123", KEEP: "1" };
		expect(takeProgramResumeToken(env)).toBe("abc123");
		expect(env.OSC7577_TOKEN).toBeUndefined();
		expect(env.KEEP).toBe("1");
		expect(takeProgramResumeToken(env)).toBeUndefined();
		expect(takeProgramResumeToken({ OSC7577_TOKEN: "" })).toBeUndefined();
	});

	it("encodes base64 argv/cwd and authenticates the report body with SHA-256", () => {
		const seq = formatProgramResume(
			{ argv: ["kimi", "-r", "session-1"], cwd: "/tmp/work dir" },
			sender,
		);
		expect(seq).toBeDefined();
		const fields = decodeOsc7577(seq!);
		expect(fields.pid).toBe("4242");
		expect(fields.time).toBe("1700000000");
		expect(fields.argv!.split(",").map((part) => Buffer.from(part, "base64").toString("utf8"))).toEqual([
			"kimi",
			"-r",
			"session-1",
		]);
		expect(Buffer.from(fields.cwd!, "base64").toString("utf8")).toBe("/tmp/work dir");
		const payloadWithoutMac = seq!.slice("\x1b]7577;".length, seq!.lastIndexOf(":mac="));
		const expectedMac = createHash("sha256").update(`${payloadWithoutMac}:secret-token`, "utf8").digest("hex");
		expect(fields.mac).toBe(expectedMac);
	});

	it("encodes clear=1 reports", () => {
		const seq = formatProgramResumeClear(sender);
		const fields = decodeOsc7577(seq);
		expect(fields.clear).toBe("1");
		expect(fields.pid).toBe("4242");
	});

	it("returns undefined for non-reportable commands or oversized reports", () => {
		expect(formatProgramResume({ argv: [] }, sender)).toBeUndefined();
		expect(formatProgramResume({ argv: ["./local-bin"] }, sender)).toBeUndefined();
		expect(formatProgramResume({ argv: ["-bad"] }, sender)).toBeUndefined();
		expect(formatProgramResume({ argv: ["kimi"], cwd: "relative/dir" }, sender)).toBeUndefined();
		expect(formatProgramResume({ argv: ["kimi", "bad\narg"] }, sender)).toBeUndefined();
		expect(formatProgramResume({ argv: Array.from({ length: 65 }, (_, i) => `a${i}`) }, sender)).toBeUndefined();
		expect(formatProgramResume({ argv: ["kimi", "x".repeat(2000)] }, sender)).toBeUndefined();
	});
});

describe("formatProgramResume", () => {
	const sender = { token: "dummy-token-replace-me", pid: 74877, time: 1795543200 };

	it("matches the spec's Neovim example", () => {
		expect(
			formatProgramResume({ argv: ["nvim", "-S", "/home/user/.local/state/nvim/sessions/8f2c1d.vim"] }, sender),
		).toBe(
			"\x1b]7577;pid=74877:time=1795543200:argv=bnZpbQ==,LVM=,L2hvbWUvdXNlci8ubG9jYWwvc3RhdGUvbnZpbS9zZXNzaW9ucy84ZjJjMWQudmlt:mac=9dbb99bfb856749a87563839d7ce9062818d78cf25909db93f309e0cd3b1909b\x1b\\",
		);
	});

	it("matches the spec's lazygit example with a cwd", () => {
		expect(
			formatProgramResume({ argv: ["lazygit"], cwd: "/home/user/src/project" }, sender),
		).toBe(
			"\x1b]7577;pid=74877:time=1795543200:argv=bGF6eWdpdA==:cwd=L2hvbWUvdXNlci9zcmMvcHJvamVjdA==:mac=35cb909805c380336efd3689a125acc774a9dec8422a1d21492ebec06ca758e1\x1b\\",
		);
	});

	it("matches the spec's wrapper example", () => {
		expect(
			formatProgramResume({ argv: ["resume-wrap", "ssh", "devbox"] }, { ...sender, pid: 90412 }),
		).toBe(
			"\x1b]7577;pid=90412:time=1795543200:argv=cmVzdW1lLXdyYXA=,c3No,ZGV2Ym94:mac=e76149d0ba54a83570ffab0583867dacdfa23928ba9d18604f0badea88b62b65\x1b\\",
		);
	});

	it("keeps empty arguments after the program", () => {
		expect(formatProgramResume({ argv: ["pi", ""] }, sender) ?? "").toMatch(/:argv=cGk=,:mac=/);
	});

	it("returns undefined for commands the protocol cannot carry", () => {
		const unreportable = [
			{ argv: [] },
			{ argv: [""] },
			{ argv: ["./run.sh"] },
			{ argv: ["bin/pi"] },
			{ argv: ["-pi"] },
			{ argv: ["pi", "line\nbreak"] },
			{ argv: ["pi", "c1\u009bcontrol"] },
			{ argv: ["pi", "lone \ud800 surrogate"] },
			{ argv: ["pi"], cwd: "project" },
			{ argv: ["pi"], cwd: "/tmp/\x1b" },
			{ argv: ["pi", ...Array.from({ length: 64 }, () => "x")] },
			{ argv: ["pi", "x".repeat(2048)] },
		];
		for (const command of unreportable) {
			expect(formatProgramResume(command, sender)).toBeUndefined();
		}
		expect(formatProgramResume({ argv: ["/usr/local/bin/pi"], cwd: "/" }, sender)).not.toBeUndefined();
	});
});

describe("formatProgramResumeClear", () => {
	const sender = { token: "dummy-token-replace-me", pid: 74877, time: 1795543200 };

	it("matches the spec's Neovim clear example", () => {
		expect(formatProgramResumeClear(sender)).toBe(
			"\x1b]7577;pid=74877:time=1795543200:clear=1:mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93\x1b\\",
		);
	});
});

describe("takeProgramResumeToken", () => {
	it("returns the token and removes it from the environment", () => {
		const env: NodeJS.ProcessEnv = { OSC7577_TOKEN: "abc", PATH: "/bin" };
		expect(takeProgramResumeToken(env)).toBe("abc");
		expect(env).toEqual({ PATH: "/bin" });
	});

	it("treats a missing or empty token as no support", () => {
		const env: NodeJS.ProcessEnv = { OSC7577_TOKEN: "" };
		expect(takeProgramResumeToken(env)).toBeUndefined();
		expect(env).toEqual({});
		expect(takeProgramResumeToken({})).toBeUndefined();
	});
});
