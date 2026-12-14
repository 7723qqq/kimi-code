const std = @import("std");

const check = @import("../check.zig");
const fsutil = @import("../fsutil.zig");

/// The goal judge wiring, asserted as one invariant.
///
/// Goal completion is gated by an independent judge at two call sites: the
/// UpdateGoal tool asks before marking a goal complete or blocked, and the
/// goal service asks after every goal-driven turn. The judge service is
/// registered by the goal feature — there is no other registration path.
/// Every edge of that wiring has been dropped before by a change that read
/// the judge as dead code (aa4f3b6 deleted the module, a fork reconciliation
/// dropped its imports, a tool rewrite dropped the UpdateGoal call), and
/// each loss was silent: goal completion simply stopped being judged. This
/// check names the edges so dropping one fails review instead.
const INDEX_PATH = "packages/agent-core-v2/src/index.ts";
const FEATURE_PATH = "packages/agent-core-v2/src/features/goal/goalFeature.ts";
const JUDGE_PATH = "packages/agent-core-v2/src/agent/goal/judge/goalJudgeService.ts";
const TOOL_PATH = "packages/agent-core-v2/src/features/goal/tools/update-goal/updateGoalTool.ts";
const SERVICE_PATH = "packages/agent-core-v2/src/features/goal/goalService.ts";

const EVIDENCE = "the goal judge was already lost twice when its wiring was dropped as dead code; restore the edge instead of deleting this check";

const Texts = struct {
    index: ?[]const u8,
    feature: ?[]const u8,
    judge: ?[]const u8,
    tool: ?[]const u8,
    service: ?[]const u8,
};

const BrokenEdge = struct {
    file: []const u8,
    message: []const u8,
};

pub fn run(ctx: *check.Context) !void {
    const index = fsutil.readFileAllocOrNull(ctx.alloc, ctx.io, ctx.root_dir, INDEX_PATH);
    defer if (index) |text| ctx.alloc.free(text);
    const feature = fsutil.readFileAllocOrNull(ctx.alloc, ctx.io, ctx.root_dir, FEATURE_PATH);
    defer if (feature) |text| ctx.alloc.free(text);
    const judge = fsutil.readFileAllocOrNull(ctx.alloc, ctx.io, ctx.root_dir, JUDGE_PATH);
    defer if (judge) |text| ctx.alloc.free(text);
    const tool = fsutil.readFileAllocOrNull(ctx.alloc, ctx.io, ctx.root_dir, TOOL_PATH);
    defer if (tool) |text| ctx.alloc.free(text);
    const service = fsutil.readFileAllocOrNull(ctx.alloc, ctx.io, ctx.root_dir, SERVICE_PATH);
    defer if (service) |text| ctx.alloc.free(text);

    const edges = try brokenEdges(ctx.alloc, .{
        .index = index,
        .feature = feature,
        .judge = judge,
        .tool = tool,
        .service = service,
    });
    defer ctx.alloc.free(edges);

    for (edges) |edge| {
        try ctx.report.add(.{
            .check = "goal-judge-wiring",
            .severity = .err,
            .file = edge.file,
            .message = edge.message,
            .evidence = EVIDENCE,
        });
    }
}

fn brokenEdges(alloc: std.mem.Allocator, texts: Texts) ![]BrokenEdge {
    var edges: std.ArrayList(BrokenEdge) = .empty;
    errdefer edges.deinit(alloc);

    if (!contains(texts.index, "features/goal/goalFeature")) {
        try edges.append(alloc, .{
            .file = INDEX_PATH,
            .message = "engine entry no longer imports the goal feature, so the goal judge is never registered",
        });
    }
    if (!contains(texts.feature, "contributeAgentService(IAgentGoalJudgeService, AgentGoalJudgeService")) {
        try edges.append(alloc, .{
            .file = FEATURE_PATH,
            .message = "goal feature no longer registers the goal judge service",
        });
    }
    if (contains(texts.judge, "registerScopedService")) {
        try edges.append(alloc, .{
            .file = JUDGE_PATH,
            .message = "goal judge self-registers at module bottom; register it from the goal feature instead (single registration path)",
        });
    }
    if (texts.tool == null or countOccurrences(texts.tool.?, "judge.evaluate") < 2) {
        try edges.append(alloc, .{
            .file = TOOL_PATH,
            .message = "UpdateGoal must judge both complete and blocked submissions before acting on either",
        });
    } else if (!orderedBefore(texts.tool.?, "judge.evaluate", "markComplete")) {
        try edges.append(alloc, .{
            .file = TOOL_PATH,
            .message = "UpdateGoal marks the goal complete before the judge evaluates it",
        });
    }
    if (!contains(texts.service, "await evaluateGoalCondition")) {
        try edges.append(alloc, .{
            .file = SERVICE_PATH,
            .message = "goal turn-end no longer evaluates the completion condition",
        });
    }
    if (!contains(texts.service, "get(IAgentGoalJudgeService)")) {
        try edges.append(alloc, .{
            .file = SERVICE_PATH,
            .message = "goal service no longer resolves the goal judge for the turn-end evaluation",
        });
    }

    return edges.toOwnedSlice(alloc);
}

fn contains(text: ?[]const u8, needle: []const u8) bool {
    const slice = text orelse return false;
    return std.mem.indexOf(u8, slice, needle) != null;
}

fn orderedBefore(text: []const u8, first: []const u8, second: []const u8) bool {
    const first_at = std.mem.indexOf(u8, text, first) orelse return false;
    const second_at = std.mem.indexOf(u8, text, second) orelse return false;
    return first_at < second_at;
}

fn countOccurrences(text: []const u8, needle: []const u8) usize {
    var count: usize = 0;
    var rest = text;
    while (std.mem.indexOf(u8, rest, needle)) |at| {
        count += 1;
        rest = rest[at + needle.len ..];
    }
    return count;
}

const testing = std.testing;

const good_texts = Texts{
    .index = "import '#/features/goal/goalFeature';",
    .feature = "this.contributeAgentService(IAgentGoalJudgeService, AgentGoalJudgeService, { activation: ScopeActivation.OnScopeCreated });",
    .judge = "export class AgentGoalJudgeService {}",
    .tool = "const a = await this.judge.evaluate(g, {}); await this.goal.markComplete({}); const b = await this.judge.evaluate(g, {}); await this.goal.markBlocked({});",
    .service = "const verdict = await evaluateGoalCondition(context, state); const judge = runtime.get(IAgentGoalJudgeService);",
};

test "brokenEdges accepts the intact wiring" {
    const alloc = testing.allocator;
    const edges = try brokenEdges(alloc, good_texts);
    defer alloc.free(edges);
    try testing.expectEqual(@as(usize, 0), edges.len);
}

test "brokenEdges names each dropped edge" {
    const alloc = testing.allocator;

    var texts = good_texts;
    texts.feature = "this.contributeTool(IUpdateGoalTool, UpdateGoalTool, {});";
    var edges = try brokenEdges(alloc, texts);
    defer alloc.free(edges);
    try testing.expectEqual(@as(usize, 1), edges.len);
    try testing.expectEqualStrings(FEATURE_PATH, edges[0].file);

    texts = good_texts;
    texts.judge = "registerScopedService(LifecycleScope.Agent, IAgentGoalJudgeService, AgentGoalJudgeService);";
    edges = try brokenEdges(alloc, texts);
    defer alloc.free(edges);
    try testing.expectEqual(@as(usize, 1), edges.len);
    try testing.expectEqualStrings(JUDGE_PATH, edges[0].file);

    texts = good_texts;
    texts.tool = "await this.goal.markComplete({}); const a = await this.judge.evaluate(g, {});";
    edges = try brokenEdges(alloc, texts);
    defer alloc.free(edges);
    try testing.expect(edges.len >= 1);
    try testing.expectEqualStrings(TOOL_PATH, edges[0].file);

    texts = good_texts;
    texts.service = "const judge = runtime.get(IAgentGoalJudgeService);";
    edges = try brokenEdges(alloc, texts);
    defer alloc.free(edges);
    try testing.expectEqual(@as(usize, 1), edges.len);
    try testing.expectEqualStrings(SERVICE_PATH, edges[0].file);
}
