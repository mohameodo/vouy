//! `git_status_summary`: compact working-tree status, branch state, and
//! optional bounded diff (`--stat` + capped unified hunks) in one read-only
//! call. Runs git exclusively through `safe_git`, so it needs no shell
//! approval and never executes repository-configured hooks or diff drivers.

const std = @import("std");
const common = @import("common.zig");
const io_mod = @import("../../core/shared/io.zig");
const model_context_encoding = @import("../../core/shared/model_context_encoding.zig");
const safe_git = @import("../../core/shell_command/safe_git.zig");
const text_utils = @import("../../core/shared/text_utils.zig");
const tool_args = @import("../../core/tooling/tool_args.zig");
const tool_dispatch = @import("../../core/tooling/tool_dispatch.zig");

const Allocator = std.mem.Allocator;
const tool_name = "git_status_summary";

const default_max_files: usize = 80;
const max_files_cap: usize = 300;
const default_max_diff_lines: usize = 200;
const max_diff_lines_cap: usize = 600;
const max_line_bytes: usize = 240;
const git_timeout_ms: i64 = 20_000;

pub const Input = struct {
    path: []u8,
    include_diff: bool = false,
    staged: bool = false,
    max_diff_lines: usize = default_max_diff_lines,
    max_files: usize = default_max_files,

    pub fn deinit(self: *Input, alloc: Allocator) void {
        alloc.free(self.path);
        self.* = .{ .path = &.{} };
    }
};

pub fn decode(ctx: tool_dispatch.DispatchContext, args_json: []const u8) tool_dispatch.DispatchError!tool_dispatch.DecodeResult {
    var args: tool_args.ArgsDecoder = .{ .alloc = ctx.allocator, .scratch = ctx.scratch_allocator, .tool = tool_name };
    var parsed = args.parse(args_json) catch |err| return .{ .failure = try args.takeFailure(err) };
    defer parsed.deinit();
    const obj = parsed.value.object;

    const path = args.optionalString(obj, "path") catch |err| return .{ .failure = try args.takeFailure(err) };
    const include_diff = switch (obj.get("include_diff") orelse std.json.Value.null) {
        .null => false,
        .bool => |v| v,
        else => return .{ .failure = try ctx.allocator.dupe(u8, "git_status_summary field \"include_diff\" must be a boolean") },
    };
    const staged = switch (obj.get("staged") orelse std.json.Value.null) {
        .null => false,
        .bool => |v| v,
        else => return .{ .failure = try ctx.allocator.dupe(u8, "git_status_summary field \"staged\" must be a boolean") },
    };
    const max_diff_lines: usize = switch (obj.get("max_diff_lines") orelse std.json.Value.null) {
        .null => default_max_diff_lines,
        .integer => |v| if (v < 1)
            return .{ .failure = try ctx.allocator.dupe(u8, "git_status_summary field \"max_diff_lines\" must be at least 1") }
        else
            @intCast(@min(v, max_diff_lines_cap)),
        else => return .{ .failure = try ctx.allocator.dupe(u8, "git_status_summary field \"max_diff_lines\" must be an integer") },
    };
    const max_files: usize = switch (obj.get("max_files") orelse std.json.Value.null) {
        .null => default_max_files,
        .integer => |v| if (v < 1)
            return .{ .failure = try ctx.allocator.dupe(u8, "git_status_summary field \"max_files\" must be at least 1") }
        else
            @intCast(@min(v, max_files_cap)),
        else => return .{ .failure = try ctx.allocator.dupe(u8, "git_status_summary field \"max_files\" must be an integer") },
    };

    const effective_path = if (path) |p| (if (std.mem.trim(u8, p, " \t\r\n").len == 0) "." else p) else ".";
    const input = try ctx.allocator.create(Input);
    errdefer ctx.allocator.destroy(input);
    input.* = .{
        .path = try ctx.allocator.dupe(u8, effective_path),
        .include_diff = include_diff,
        .staged = staged,
        .max_diff_lines = max_diff_lines,
        .max_files = max_files,
    };
    return .{ .input = .{ .ptr = input, .deinit_fn = inputDeinit } };
}

fn inputDeinit(ptr: *anyopaque, alloc: Allocator) void {
    const input: *Input = @ptrCast(@alignCast(ptr));
    input.deinit(alloc);
    alloc.destroy(input);
}

pub fn validate(_: tool_dispatch.DispatchContext, _: tool_dispatch.ToolInput) tool_dispatch.DispatchError!?[]u8 {
    return null;
}

pub fn call(ctx: tool_dispatch.DispatchContext, erased: tool_dispatch.ToolInput) tool_dispatch.DispatchError!tool_dispatch.ToolResult {
    const input = erased.as(Input);
    var arena_state = common.callArena(ctx);
    defer arena_state.deinit();
    const arena = arena_state.allocator();

    const absolute = switch (try common.resolveWorkspaceEntry(ctx, arena, tool_name, input.path)) {
        .failure => |body| return .{ .failure = body },
        .absolute => |value| value,
    };
    const shown = model_context_encoding.scalar(try common.displayPath(arena, ctx.workspace_root, absolute));
    const is_directory = if (io_mod.statFile(std.Io.Dir.cwd(), absolute, .{})) |stat| stat.kind == .directory else |_| false;
    const cwd = if (is_directory) absolute else std.Io.Dir.path.dirname(absolute) orelse absolute;
    const target = if (is_directory) "." else std.Io.Dir.path.basename(absolute);

    const limits: safe_git.Limits = .{ .timeout_ms = git_timeout_ms, .max_stdout = 1024 * 1024, .cancel = ctx.cancel_flag };
    const ready = switch (try safe_git.prepareWithin(arena, cwd, limits)) {
        .ready => |value| value,
        .refused => |reason| return .{ .failure = try refusal(ctx, reason) },
    };
    if (ready.git_dir == null) {
        return .{ .failure = try common.fail(ctx, "git_status_summary: {f} is not in a git repository.", .{shown}) };
    }

    const status_args = [_][]const u8{ "--porcelain=v1", "--branch", "--", target };
    const status_out = switch (try safe_git.runRead(arena, ready, .status, &status_args, cwd, limits)) {
        .ok => |stdout| stdout,
        .failed => |failure| return .{ .failure = try gitFailure(ctx, shown, failure) },
    };

    var stat_out: ?[]const u8 = null;
    var diff_out: ?[]const u8 = null;
    if (input.include_diff) {
        var stat_args: std.ArrayList([]const u8) = .empty;
        if (input.staged) try stat_args.append(arena, "--cached");
        try stat_args.appendSlice(arena, &.{ "--stat", "--no-color", "--", target });
        stat_out = switch (try safe_git.runRead(arena, ready, .diff, stat_args.items, cwd, limits)) {
            .ok => |stdout| stdout,
            .failed => |failure| return .{ .failure = try gitFailure(ctx, shown, failure) },
        };

        var diff_args: std.ArrayList([]const u8) = .empty;
        if (input.staged) try diff_args.append(arena, "--cached");
        try diff_args.appendSlice(arena, &.{ "--unified=3", "--no-color", "--", target });
        diff_out = switch (try safe_git.runRead(arena, ready, .diff, diff_args.items, cwd, limits)) {
            .ok => |stdout| stdout,
            .failed => |failure| return .{ .failure = try gitFailure(ctx, shown, failure) },
        };
    }

    var out: std.Io.Writer.Allocating = .init(ctx.allocator);
    defer out.deinit();
    render(arena, &out.writer, shown, status_out, stat_out, diff_out, input) catch return error.OutOfMemory;
    return .{ .success = try out.toOwnedSlice() };
}

fn refusal(ctx: tool_dispatch.DispatchContext, reason: safe_git.Refusal) Allocator.Error![]u8 {
    return ctx.allocator.dupe(u8, switch (reason) {
        .git_missing => "git_status_summary: git is not installed in a standard location.",
        .git_too_old => "git_status_summary: the installed git is too old.",
        .timed_out => "git_status_summary: git did not answer in time.",
        .cancelled => "git_status_summary was cancelled",
        else => "git_status_summary: this repository's git config cannot be read safely. Use git in the shell instead.",
    });
}

fn gitFailure(ctx: tool_dispatch.DispatchContext, shown: anytype, failure: anytype) Allocator.Error![]u8 {
    return switch (failure) {
        .timeout => common.fail(ctx, "git_status_summary: git took longer than {d} seconds on {f}.", .{ @divTrunc(git_timeout_ms, 1000), shown }),
        .cancelled => ctx.allocator.dupe(u8, "git_status_summary was cancelled"),
        .output_too_large => common.fail(ctx, "git_status_summary: too much git output for {f}. Pass a narrower path.", .{shown}),
        else => common.fail(ctx, "git_status_summary: git could not run ({s}).", .{@tagName(failure)}),
    };
}

const StatusGroups = struct {
    branch: []const u8 = "",
    staged: std.ArrayList([]const u8) = .empty,
    unstaged: std.ArrayList([]const u8) = .empty,
    untracked: std.ArrayList([]const u8) = .empty,
    conflicted: std.ArrayList([]const u8) = .empty,
};

fn parseStatus(arena: Allocator, status_out: []const u8) Allocator.Error!StatusGroups {
    var groups: StatusGroups = .{};
    var lines = common.LineIterator{ .text = status_out };
    while (lines.next()) |line| {
        if (line.len == 0) continue;
        if (std.mem.startsWith(u8, line, "## ")) {
            groups.branch = line[3..];
            continue;
        }
        if (line.len < 4) continue;
        const x = line[0];
        const y = line[1];
        const entry = line[3..];
        if (x == '?' and y == '?') {
            try groups.untracked.append(arena, entry);
            continue;
        }
        const is_conflict = (x == 'U' or y == 'U') or (x == 'A' and y == 'A') or (x == 'D' and y == 'D');
        if (is_conflict) {
            try groups.conflicted.append(arena, line);
            continue;
        }
        if (x != ' ' and x != '?') {
            try groups.staged.append(arena, try arena.print("{c} {s}", .{ x, entry }));
        }
        if (y != ' ' and y != '?') {
            try groups.unstaged.append(arena, try arena.print("{c} {s}", .{ y, entry }));
        }
    }
    return groups;
}

fn render(
    arena: Allocator,
    writer: *std.Io.Writer,
    shown: anytype,
    status_out: []const u8,
    stat_out: ?[]const u8,
    diff_out: ?[]const u8,
    input: *const Input,
) error{ OutOfMemory, WriteFailed }!void {
    const groups = try parseStatus(arena, status_out);
    const total_changes = groups.staged.items.len + groups.unstaged.items.len + groups.untracked.items.len + groups.conflicted.items.len;
    try writer.print("[git_status] {f}", .{shown});
    if (groups.branch.len > 0) {
        try writer.print(" ({f})", .{text_utils.terminalSafe(groups.branch)});
    }
    if (total_changes == 0) {
        try writer.writeAll(": clean working tree\n");
    } else {
        try writer.print(": {d} staged, {d} unstaged, {d} untracked", .{
            groups.staged.items.len,
            groups.unstaged.items.len,
            groups.untracked.items.len,
        });
        if (groups.conflicted.items.len > 0) {
            try writer.print(", {d} conflicted", .{groups.conflicted.items.len});
        }
        try writer.writeByte('\n');
        try renderGroup(arena, writer, "conflicted", groups.conflicted.items, input.max_files);
        try renderGroup(arena, writer, "staged", groups.staged.items, input.max_files);
        try renderGroup(arena, writer, "unstaged", groups.unstaged.items, input.max_files);
        try renderGroup(arena, writer, "untracked", groups.untracked.items, input.max_files);
    }

    if (input.include_diff) {
        const diff_label = if (input.staged) "staged diff" else "unstaged diff";
        const stat_text = std.mem.trim(u8, stat_out orelse "", " \t\r\n");
        const diff_text = diff_out orelse "";
        if (stat_text.len == 0 and std.mem.trim(u8, diff_text, " \t\r\n").len == 0) {
            try writer.print("[{s}] no changes\n", .{diff_label});
            return;
        }
        if (stat_text.len > 0) {
            try writer.print("[{s} --stat]\n", .{diff_label});
            var stat_lines = common.LineIterator{ .text = stat_text };
            var stat_count: usize = 0;
            while (stat_lines.next()) |line| {
                if (stat_count >= input.max_files + 2) {
                    try writer.writeAll("... stat truncated; pass a narrower path\n");
                    break;
                }
                try common.writeClipped(arena, writer, line, max_line_bytes);
                stat_count += 1;
            }
        }
        if (diff_text.len > 0) {
            try writer.print("[{s} hunks]\n", .{diff_label});
            var diff_lines = common.LineIterator{ .text = diff_text };
            var emitted: usize = 0;
            var truncated = false;
            while (diff_lines.next()) |line| {
                if (emitted >= input.max_diff_lines) {
                    truncated = true;
                    break;
                }
                try common.writeClipped(arena, writer, line, max_line_bytes);
                emitted += 1;
            }
            if (truncated) {
                try writer.print("... diff truncated at {d} lines; pass path or a larger max_diff_lines (up to {d})\n", .{ input.max_diff_lines, max_diff_lines_cap });
            }
        }
    }
}

fn renderGroup(
    arena: Allocator,
    writer: *std.Io.Writer,
    label: []const u8,
    items: []const []const u8,
    max_items: usize,
) error{ OutOfMemory, WriteFailed }!void {
    if (items.len == 0) return;
    try writer.print("{s} ({d}):\n", .{ label, items.len });
    const limit = @min(items.len, max_items);
    for (items[0..limit]) |item| {
        try writer.writeAll("  ");
        try common.writeClipped(arena, writer, item, max_line_bytes);
    }
    if (items.len > limit) {
        try writer.print("  ... {d} more\n", .{items.len - limit});
    }
}

pub fn readsOnly(_: tool_dispatch.ToolInput) bool {
    return true;
}

pub fn isIrreversible(_: tool_dispatch.ToolInput) bool {
    return false;
}

fn testGit(workspace: []const u8, argv: []const []const u8) !void {
    const process_group = @import("../../core/shared/process_group.zig");
    var full: std.ArrayList([]const u8) = .empty;
    defer full.deinit(std.testing.allocator);
    try full.appendSlice(std.testing.allocator, &.{ "/usr/bin/git", "-c", "user.name=Ada", "-c", "user.email=ada@example.com", "-c", "commit.gpgsign=false" });
    try full.appendSlice(std.testing.allocator, argv);
    const result = try process_group.runChild(std.testing.allocator, io_mod.getIo(), .{ .argv = full.items, .cwd = .{ .path = workspace } });
    std.testing.allocator.free(result.stdout);
    std.testing.allocator.free(result.stderr);
    if (result.term != .exited or result.term.exited != 0) return error.SkipZigTest;
}

test "git_status_summary decodes options and rejects invalid values" {
    const alloc = std.testing.allocator;
    const bad = try common.testRun(".", decode, call, "{\"max_diff_lines\":0}");
    defer bad.deinit(alloc);
    try std.testing.expectEqualStrings("git_status_summary field \"max_diff_lines\" must be at least 1", bad.failure);

    const bad_bool = try common.testRun(".", decode, call, "{\"include_diff\":\"yes\"}");
    defer bad_bool.deinit(alloc);
    try std.testing.expectEqualStrings("git_status_summary field \"include_diff\" must be a boolean", bad_bool.failure);
}

test "git_status_summary reports clean tree, staged/unstaged/untracked changes, and bounded diffs" {
    if (comptime @import("builtin").target.os.tag == .windows) return error.SkipZigTest;
    const alloc = std.testing.allocator;
    var tmp = std.testing.tmpDir(.{});
    defer tmp.cleanup();
    const workspace = try common.testWorkspace(alloc, &tmp);
    defer alloc.free(workspace);

    const nogit_dir = try std.fmt.allocPrint(alloc, "/tmp/vouy-git-status-nogit-{d}", .{io_mod.nanoTimestamp()});
    defer alloc.free(nogit_dir);
    defer std.Io.Dir.cwd().deleteTree(io_mod.getIo(), nogit_dir) catch {};
    try std.Io.Dir.cwd().createDirPath(io_mod.getIo(), nogit_dir);
    const nogit_workspace = try io_mod.realpathAlloc(alloc, nogit_dir);
    defer alloc.free(nogit_workspace);
    const not_git = try common.testRun(nogit_workspace, decode, call, "{}");
    defer not_git.deinit(alloc);
    try std.testing.expect(not_git == .failure);
    try std.testing.expect(std.mem.find(u8, not_git.failure, "not in a git repository") != null);

    try common.testWriteFile(&tmp, "a.txt", "one\ntwo\nthree\n");
    try testGit(workspace, &.{ "init", "-q" });
    try testGit(workspace, &.{ "add", "-A" });
    try testGit(workspace, &.{ "commit", "-q", "-m", "initial" });

    const clean = try common.testRun(workspace, decode, call, "{}");
    defer clean.deinit(alloc);
    try std.testing.expect(std.mem.find(u8, clean.success, "clean working tree") != null);

    try common.testWriteFile(&tmp, "staged.txt", "staged line\n");
    try testGit(workspace, &.{ "add", "staged.txt" });
    try common.testWriteFile(&tmp, "a.txt", "one\nTWO\nthree\n");
    try common.testWriteFile(&tmp, "new.txt", "untracked\n");

    const summary = try common.testRun(workspace, decode, call, "{\"include_diff\":true,\"max_diff_lines\":3}");
    defer summary.deinit(alloc);
    try std.testing.expect(std.mem.find(u8, summary.success, "1 staged, 1 unstaged, 1 untracked") != null);
    try std.testing.expect(std.mem.find(u8, summary.success, "staged (1):") != null);
    try std.testing.expect(std.mem.find(u8, summary.success, "unstaged (1):") != null);
    try std.testing.expect(std.mem.find(u8, summary.success, "untracked (1):") != null);
    try std.testing.expect(std.mem.find(u8, summary.success, "[unstaged diff --stat]") != null);
    try std.testing.expect(std.mem.find(u8, summary.success, "... diff truncated at 3 lines") != null);

    const staged_diff = try common.testRun(workspace, decode, call, "{\"include_diff\":true,\"staged\":true}");
    defer staged_diff.deinit(alloc);
    try std.testing.expect(std.mem.find(u8, staged_diff.success, "[staged diff --stat]") != null);
    try std.testing.expect(std.mem.find(u8, staged_diff.success, "+staged line") != null);
}
