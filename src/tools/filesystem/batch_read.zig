//! `batch_read`: read multiple workspace files or line ranges in one tool call,
//! saving round-trips and per-call overhead while sharing a bounded output
//! budget. Each successful read is recorded in `ctx.read_tracker` so follow-up
//! `edit_file` calls see fresh file snapshots. Per-entry errors (missing file,
//! binary, directory, or path outside the workspace) are reported inline so
//! one bad entry does not abort the rest of the batch.

const std = @import("std");
const fmt_rt = @import("../../core/shared/fmt_rt.zig");
const io_mod = @import("../../core/shared/io.zig");
const model_context_encoding = @import("../../core/shared/model_context_encoding.zig");
const pathing = @import("../../core/workspace/pathing.zig");
const read_tracker = @import("../../core/workspace/read_tracker.zig");
const testing_allocator = @import("../../core/shared/testing_allocator.zig");
const text_utils = @import("../../core/shared/text_utils.zig");
const tool_args = @import("../../core/tooling/tool_args.zig");
const tool_dispatch = @import("../../core/tooling/tool_dispatch.zig");

const Allocator = std.mem.Allocator;
const tool_name = "batch_read";

pub const max_files_per_call: usize = 20;
const max_snapshot_file_bytes: usize = 4 * 1024 * 1024;
const default_max_total_bytes: usize = 128 * 1024;
const max_total_bytes_cap: usize = 256 * 1024;
const default_per_file_lines: usize = 200;
const max_per_file_lines: usize = 1000;
const line_truncated_suffix = "... (line truncated)";
const whitespace = " \t\r\n";

pub const FileRequest = struct {
    path: []u8,
    start_line: usize = 1,
    line_count: usize = default_per_file_lines,

    pub fn deinit(self: *FileRequest, alloc: Allocator) void {
        alloc.free(self.path);
        self.* = .{ .path = &.{} };
    }
};

pub const Input = struct {
    files: []FileRequest,
    max_total_bytes: usize = default_max_total_bytes,

    pub fn deinit(self: *Input, alloc: Allocator) void {
        for (self.files) |*entry| entry.deinit(alloc);
        if (self.files.len > 0) alloc.free(self.files);
        self.* = .{ .files = &.{} };
    }
};

pub fn decode(ctx: tool_dispatch.DispatchContext, args_json: []const u8) tool_dispatch.DispatchError!tool_dispatch.DecodeResult {
    var args: tool_args.ArgsDecoder = .{ .alloc = ctx.allocator, .scratch = ctx.scratch_allocator, .tool = tool_name };
    var parsed = args.parse(args_json) catch |err| return .{ .failure = try args.takeFailure(err) };
    defer parsed.deinit();
    const obj = parsed.value.object;

    const files_val = obj.get("files") orelse {
        return .{ .failure = try ctx.allocator.dupe(u8, "batch_read requires array field \"files\"") };
    };
    if (files_val != .array or files_val.array.items.len == 0) {
        return .{ .failure = try ctx.allocator.dupe(u8, "batch_read field \"files\" must be a non-empty array") };
    }
    if (files_val.array.items.len > max_files_per_call) {
        return .{ .failure = try fmt_rt.allocPrint(ctx.allocator, "batch_read field \"files\" supports at most {d} entries per call", .{max_files_per_call}) };
    }

    const max_total_bytes: usize = switch (try parseOptionalPositive(ctx.allocator, obj, "max_total_bytes")) {
        .missing => default_max_total_bytes,
        .value => |value| @min(value, max_total_bytes_cap),
        .failure => |body| return .{ .failure = body },
    };

    var items = try ctx.allocator.alloc(FileRequest, files_val.array.items.len);
    var filled: usize = 0;
    var committed = false;
    defer if (!committed) {
        for (items[0..filled]) |*item| item.deinit(ctx.allocator);
        ctx.allocator.free(items);
    };

    for (files_val.array.items, 0..) |entry, idx| {
        if (entry != .object) {
            return .{ .failure = try fmt_rt.allocPrint(ctx.allocator, "batch_read files[{d}] must be an object with \"path\"", .{idx}) };
        }
        const raw_path = args.requiredString(entry.object, "path") catch |err| return .{ .failure = try args.takeFailure(err) };
        const trimmed_path = std.mem.trim(u8, raw_path, whitespace);
        if (trimmed_path.len == 0) {
            return .{ .failure = try fmt_rt.allocPrint(ctx.allocator, "batch_read files[{d}] field \"path\" must not be empty", .{idx}) };
        }
        const start_line: usize = switch (try parseOptionalPositive(ctx.allocator, entry.object, "start_line")) {
            .missing => 1,
            .value => |value| value,
            .failure => |body| return .{ .failure = body },
        };
        const line_count: usize = switch (try parseOptionalPositive(ctx.allocator, entry.object, "line_count")) {
            .missing => default_per_file_lines,
            .value => |value| @min(value, max_per_file_lines),
            .failure => |body| return .{ .failure = body },
        };
        items[idx] = .{
            .path = try ctx.allocator.dupe(u8, trimmed_path),
            .start_line = start_line,
            .line_count = line_count,
        };
        filled += 1;
    }

    const input = try ctx.allocator.create(Input);
    input.* = .{
        .files = items,
        .max_total_bytes = max_total_bytes,
    };
    committed = true;
    return .{ .input = .{ .ptr = input, .deinit_fn = inputDeinit } };
}

const PositiveParse = union(enum) {
    missing,
    value: usize,
    failure: []u8,
};

fn parseOptionalPositive(alloc: Allocator, object: std.json.ObjectMap, key: []const u8) tool_dispatch.DispatchError!PositiveParse {
    const value = object.get(key) orelse return .missing;
    if (value == .null) return .missing;
    if (value == .integer and value.integer == 0) return .missing;
    if (value != .integer or value.integer < 1) {
        return .{ .failure = try fmt_rt.allocPrint(alloc, "batch_read field \"{s}\" must be a positive integer", .{key}) };
    }
    return .{ .value = @intCast(value.integer) };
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

    var arena_state = std.heap.ArenaAllocator.init(ctx.scratch_allocator);
    defer arena_state.deinit();
    const arena = arena_state.allocator();

    var body: std.Io.Writer.Allocating = .init(arena);
    var succeeded: usize = 0;
    var failed: usize = 0;
    var budget_stopped_at: ?usize = null;

    for (input.files, 0..) |req, idx| {
        if (ctx.cancel_flag) |flag| if (flag.load(.acquire)) {
            budget_stopped_at = idx;
            break;
        };
        if (body.written().len >= input.max_total_bytes) {
            budget_stopped_at = idx;
            break;
        }
        const remaining_budget = input.max_total_bytes - body.written().len;
        const ok = try readOneEntry(ctx, arena, &body.writer, req, remaining_budget);
        if (ok) succeeded += 1 else failed += 1;
    }

    var out: std.Io.Writer.Allocating = .init(ctx.allocator);
    defer out.deinit();
    const w = &out.writer;
    fmt_rt.print(w, "[batch_read] {d}/{d} files read", .{ succeeded, input.files.len }) catch return error.OutOfMemory;
    if (failed > 0) fmt_rt.print(w, " ({d} failed)", .{failed}) catch return error.OutOfMemory;
    if (budget_stopped_at) |at| {
        fmt_rt.print(w, " ({d} skipped: output budget reached)", .{input.files.len - at}) catch return error.OutOfMemory;
    }
    w.writeByte('\n') catch return error.OutOfMemory;
    w.writeAll(body.written()) catch return error.OutOfMemory;
    if (budget_stopped_at) |at| {
        fmt_rt.print(w, "... output budget ({d} bytes) reached; unread entries: ", .{input.max_total_bytes}) catch return error.OutOfMemory;
        for (input.files[at..], 0..) |req, i| {
            if (i > 0) w.writeAll(", ") catch return error.OutOfMemory;
            w.print("{f}", .{model_context_encoding.scalar(req.path)}) catch return error.OutOfMemory;
        }
        w.writeByte('\n') catch return error.OutOfMemory;
    }
    return .{ .success = try out.toOwnedSlice() };
}

fn readOneEntry(
    ctx: tool_dispatch.DispatchContext,
    arena: Allocator,
    writer: *std.Io.Writer,
    req: FileRequest,
    budget_bytes: usize,
) Allocator.Error!bool {
    const target = pathing.resolveWorkspacePath(arena, ctx.workspace_root, req.path, .existing) catch |err| {
        if (err == error.OutOfMemory) return error.OutOfMemory;
        const reason = switch (err) {
            error.FileNotFound => "file not found",
            error.PathOutsideWorkspace => "path is outside the workspace; use read_file for external files",
            error.WorkspaceUnavailable => "no workspace folder is active",
            error.InvalidPath, error.BadPathName => "invalid path",
            else => @errorName(err),
        };
        writer.print("=== {f} (error) ===\n{s}\n", .{ model_context_encoding.scalar(req.path), reason }) catch return error.OutOfMemory;
        return false;
    };
    const rel = try pathing.workspaceRelativePath(arena, ctx.workspace_root, target);
    const display = if (rel.len == 0) "." else rel;

    const zio = io_mod.getIo();
    var file = io_mod.openExistingReadOnlyRegularFile(std.Io.Dir.cwd(), target, .no_follow) catch |err| {
        const reason = switch (err) {
            error.IsDir => "is a directory, not a regular file",
            error.DurablePathUnsafe => "not a regular file",
            error.FileNotFound => "file not found",
            else => @errorName(err),
        };
        writer.print("=== {f} (error) ===\n{s}\n", .{ model_context_encoding.scalar(display), reason }) catch return error.OutOfMemory;
        return false;
    };
    defer file.close(zio);

    const stat = file.stat(zio) catch |err| {
        writer.print("=== {f} (error) ===\n{s}\n", .{ model_context_encoding.scalar(display), @errorName(err) }) catch return error.OutOfMemory;
        return false;
    };
    const truncated_by_size = stat.size > max_snapshot_file_bytes;
    const read_len: usize = @intCast(@min(stat.size, max_snapshot_file_bytes));
    const content = try arena.alloc(u8, read_len);
    var read_buf: [8192]u8 = undefined;
    var reader = file.reader(zio, &read_buf);
    const actual_len = reader.interface.readSliceShort(content) catch |err| {
        writer.print("=== {f} (error) ===\n{s}\n", .{ model_context_encoding.scalar(display), @errorName(err) }) catch return error.OutOfMemory;
        return false;
    };
    const text = content[0..actual_len];

    if (!text_utils.isModelSafeText(text)) {
        writer.print("=== {f} (binary, {d} bytes) ===\nbinary or non-utf8 file omitted\n", .{ model_context_encoding.scalar(display), stat.size }) catch return error.OutOfMemory;
        return true;
    }

    var hasher = std.crypto.hash.sha2.Sha256.init(.{});
    hasher.update(text);
    const content_hash = hasher.finalResult();

    const effective_line_count = @min(req.line_count, ctx.max_read_file_lines);
    var line_number: usize = 1;
    var total_lines: usize = 0;
    var shown_lines: usize = 0;
    var first_shown: usize = 0;
    var last_shown: usize = 0;
    var display_truncated = false;
    var stop_display = false;

    var lines_buf: std.Io.Writer.Allocating = .init(arena);
    var start: usize = 0;
    while (start < text.len) : (line_number += 1) {
        const end = std.mem.findScalarPos(u8, text, start, '\n') orelse text.len;
        var line = text[start..end];
        if (line.len > 0 and line[line.len - 1] == '\r') line = line[0 .. line.len - 1];
        total_lines = line_number;

        if (!stop_display and line_number >= req.start_line) {
            if (shown_lines >= effective_line_count) {
                display_truncated = true;
                stop_display = true;
            } else {
                const clipped_len = text_utils.utf8BackwardBoundary(line, ctx.max_read_file_line_len);
                const line_clipped = clipped_len < line.len;
                const est_bytes = lines_buf.written().len + clipped_len + (if (line_clipped) line_truncated_suffix.len else 0) + 16;
                if (shown_lines > 0 and est_bytes > budget_bytes) {
                    display_truncated = true;
                    stop_display = true;
                } else {
                    if (first_shown == 0) first_shown = line_number;
                    last_shown = line_number;
                    lines_buf.writer.print("{d}\t", .{line_number}) catch return error.OutOfMemory;
                    lines_buf.writer.writeAll(line[0..clipped_len]) catch return error.OutOfMemory;
                    if (line_clipped) {
                        display_truncated = true;
                        lines_buf.writer.writeAll(line_truncated_suffix) catch return error.OutOfMemory;
                    }
                    lines_buf.writer.writeByte('\n') catch return error.OutOfMemory;
                    shown_lines += 1;
                }
            }
        }
        if (end == text.len) break;
        start = end + 1;
    }

    const snapshot_covers_full_file = !truncated_by_size and actual_len == stat.size;
    const model_view_covers_full_file = snapshot_covers_full_file and !display_truncated and req.start_line == 1 and shown_lines == total_lines;
    if (ctx.read_tracker) |tracker| {
        try tracker.record(target, .{
            .mtime_ns = stat.mtime.nanoseconds,
            .content_hash = content_hash,
            .model_view_covers_full_file = model_view_covers_full_file,
            .snapshot_covers_full_file = snapshot_covers_full_file,
        });
    }

    if (shown_lines > 0) {
        writer.print("=== {f} (lines {d}-{d} of {d}) ===\n", .{ model_context_encoding.scalar(display), first_shown, last_shown, total_lines }) catch return error.OutOfMemory;
        writer.writeAll(lines_buf.written()) catch return error.OutOfMemory;
    } else if (total_lines == 0) {
        writer.print("=== {f} (empty) ===\n", .{model_context_encoding.scalar(display)}) catch return error.OutOfMemory;
    } else {
        writer.print("=== {f} (start_line {d} beyond EOF; total {d} lines) ===\n", .{ model_context_encoding.scalar(display), req.start_line, total_lines }) catch return error.OutOfMemory;
    }
    if (display_truncated or !snapshot_covers_full_file) {
        writer.print("... [showing {d} of {s}{d} lines]\n", .{ shown_lines, if (snapshot_covers_full_file) "" else "at least ", total_lines }) catch return error.OutOfMemory;
    }
    return true;
}

pub fn readsOnly(_: tool_dispatch.ToolInput) bool {
    return true;
}

pub fn isIrreversible(_: tool_dispatch.ToolInput) bool {
    return false;
}

fn testRun(
    workspace: []const u8,
    args_json: []const u8,
    tracker: ?*read_tracker.ReadTracker,
    max_line_len: usize,
) !tool_dispatch.ToolResult {
    const alloc = std.testing.allocator;
    const ctx = tool_dispatch.DispatchContext{
        .allocator = alloc,
        .scratch_allocator = alloc,
        .workspace_root = workspace,
        .read_tracker = tracker,
        .max_read_file_line_len = max_line_len,
    };
    const decoded = try decode(ctx, args_json);
    switch (decoded) {
        .failure => |body| return .{ .failure = body },
        .input => |input| {
            defer input.deinit(alloc);
            return call(ctx, input);
        },
    }
}

test "batch_read decode validates inputs and parses in scratch allocator" {
    const alloc = std.testing.allocator;
    const bad_cases = [_]struct { json: []const u8, expected: []const u8 }{
        .{ .json = "{}", .expected = "batch_read requires array field \"files\"" },
        .{ .json = "{\"files\":[]}", .expected = "batch_read field \"files\" must be a non-empty array" },
        .{ .json = "{\"files\":[1]}", .expected = "batch_read files[0] must be an object with \"path\"" },
        .{ .json = "{\"files\":[{\"path\":\"  \"}]}", .expected = "batch_read files[0] field \"path\" must not be empty" },
        .{ .json = "{\"files\":[{\"path\":\"a.zig\",\"start_line\":-1}]}", .expected = "batch_read field \"start_line\" must be a positive integer" },
    };
    for (bad_cases) |case| {
        const res = try decode(.{ .allocator = alloc, .scratch_allocator = alloc }, case.json);
        switch (res) {
            .failure => |body| {
                defer alloc.free(body);
                try std.testing.expectEqualStrings(case.expected, body);
            },
            .input => |input| {
                input.deinit(alloc);
                return error.TestExpectedFailure;
            },
        }
    }

    const padded = "{\"files\":[{\"path\":\"a.zig\",\"start_line\":2,\"line_count\":5}],\"pad\":[" ++ text_utils.repeat("1,", 8 * 1024) ++ "0]}";
    var turn: testing_allocator.TurnArena = .init();
    defer turn.deinit();
    const decoded = try decode(.{ .allocator = turn.allocator(), .scratch_allocator = alloc }, padded);
    const input = decoded.input.as(Input);
    try std.testing.expectEqual(@as(usize, 1), input.files.len);
    try std.testing.expectEqualStrings("a.zig", input.files[0].path);
    try std.testing.expectEqual(@as(usize, 2), input.files[0].start_line);
    try std.testing.expectEqual(@as(usize, 5), input.files[0].line_count);
    try std.testing.expect(turn.requested_bytes < 4096);
}

test "batch_read reads multiple files, records tracker snapshots, and isolates per-file errors" {
    const alloc = std.testing.allocator;
    var tmp = std.testing.tmpDir(.{});
    defer tmp.cleanup();
    try tmp.dir.createDirPath(io_mod.getIo(), "ws/src");
    try tmp.dir.writeFile(std.testing.io, .{ .sub_path = "outside.txt", .data = "secret\n" });
    try tmp.dir.writeFile(std.testing.io, .{ .sub_path = "ws/src/a.zig", .data = "line1\nline2\nline3\n" });
    try tmp.dir.writeFile(std.testing.io, .{ .sub_path = "ws/src/b.zig", .data = "hello\n" });
    const root = try io_mod.dirRealpathAlloc(alloc, tmp.dir, ".");
    defer alloc.free(root);
    const workspace = try std.Io.Dir.path.join(alloc, &.{ root, "ws" });
    defer alloc.free(workspace);

    var tracker = read_tracker.ReadTracker.init(alloc);
    defer tracker.deinit();

    const result = try testRun(
        workspace,
        "{\"files\":[{\"path\":\"src/a.zig\",\"start_line\":2,\"line_count\":1},{\"path\":\"missing.zig\"},{\"path\":\"../outside.txt\"},{\"path\":\"src/b.zig\"}]}",
        &tracker,
        200,
    );
    defer result.deinit(alloc);

    const out = result.success;
    try std.testing.expect(std.mem.find(u8, out, "[batch_read] 2/4 files read (2 failed)") != null);
    try std.testing.expect(std.mem.find(u8, out, "=== src/a.zig (lines 2-2 of 3) ===\n2\tline2\n") != null);
    try std.testing.expect(std.mem.find(u8, out, "=== missing.zig (error) ===\nfile not found\n") != null);
    try std.testing.expect(std.mem.find(u8, out, "=== ../outside.txt (error) ===\npath is outside the workspace") != null);
    try std.testing.expect(std.mem.find(u8, out, "=== src/b.zig (lines 1-1 of 1) ===\n1\thello\n") != null);

    const a_abs = try std.Io.Dir.path.join(alloc, &.{ workspace, "src/a.zig" });
    defer alloc.free(a_abs);
    const b_abs = try std.Io.Dir.path.join(alloc, &.{ workspace, "src/b.zig" });
    defer alloc.free(b_abs);
    try std.testing.expect(!tracker.lookup(a_abs).?.model_view_covers_full_file);
    try std.testing.expect(tracker.lookup(b_abs).?.model_view_covers_full_file);
}

test "batch_read clips long UTF-8 lines safely and enforces shared byte budget" {
    const alloc = std.testing.allocator;
    var tmp = std.testing.tmpDir(.{});
    defer tmp.cleanup();
    try tmp.dir.writeFile(std.testing.io, .{ .sub_path = "u.txt", .data = "12345678€tail\n" });
    try tmp.dir.writeFile(std.testing.io, .{ .sub_path = "second.txt", .data = "should be skipped\n" });
    const workspace = try io_mod.dirRealpathAlloc(alloc, tmp.dir, ".");
    defer alloc.free(workspace);

    const result = try testRun(
        workspace,
        "{\"files\":[{\"path\":\"u.txt\"},{\"path\":\"second.txt\"}],\"max_total_bytes\":50}",
        null,
        9,
    );
    defer result.deinit(alloc);

    try std.testing.expect(std.unicode.utf8ValidateSlice(result.success));
    try std.testing.expect(std.mem.find(u8, result.success, "1\t12345678... (line truncated)\n") != null);
    try std.testing.expect(std.mem.find(u8, result.success, "unread entries: second.txt") != null);
}
