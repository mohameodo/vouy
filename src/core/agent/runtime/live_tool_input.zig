const std = @import("std");
const debug_trace = @import("../../shared/debug_trace.zig");
const runtime_deps = @import("deps.zig");

const Allocator = std.mem.Allocator;
const AgentRuntimeDeps = runtime_deps.AgentRuntimeDeps;

pub const interval_ms: i64 = 80;

pub const LiveToolInput = struct {
    calls: std.ArrayList(Call) = .empty,

    const Call = struct {
        id: []u8,
        name: []u8,
        sent_at_ms: i64,
        pending: std.ArrayList(u8) = .empty,

        fn deinit(self: *Call, alloc: Allocator) void {
            alloc.free(self.id);
            alloc.free(self.name);
            self.pending.deinit(alloc);
        }
    };

    pub fn observe(
        self: *LiveToolInput,
        alloc: Allocator,
        hooks: *const AgentRuntimeDeps,
        now_ms: i64,
        id: []const u8,
        name: []const u8,
        arguments: []const u8,
    ) void {
        if (hooks.push_tool_input == null or arguments.len == 0) return;
        const tool = hooks.tool_registry.lookup(name) orelse return;
        if (tool.executor_kind != .host) return;
        const call = for (self.calls.items) |*known| {
            if (std.mem.eql(u8, known.id, id)) break known;
        } else {
            self.flush(hooks);
            self.add(alloc, now_ms, id, name) catch |err| {
                debug_trace.logf("agent", "live tool input not tracked call={s} err={s}", .{ id, @errorName(err) });
                return;
            };
            send(hooks, id, name, arguments);
            return;
        };
        const waited = now_ms - call.sent_at_ms;
        if (waited >= 0 and waited < interval_ms) {
            call.pending.clearRetainingCapacity();
            call.pending.appendSlice(alloc, arguments) catch |err| {
                debug_trace.logf("agent", "live tool input not kept call={s} err={s}", .{ id, @errorName(err) });
            };
            return;
        }
        call.pending.clearRetainingCapacity();
        call.sent_at_ms = now_ms;
        send(hooks, id, name, arguments);
    }

    pub fn flush(self: *LiveToolInput, hooks: *const AgentRuntimeDeps) void {
        for (self.calls.items) |*call| {
            if (call.pending.items.len == 0) continue;
            send(hooks, call.id, call.name, call.pending.items);
            call.pending.clearRetainingCapacity();
        }
    }

    pub fn clear(self: *LiveToolInput, alloc: Allocator) void {
        for (self.calls.items) |*call| call.deinit(alloc);
        self.calls.clearRetainingCapacity();
    }

    pub fn deinit(self: *LiveToolInput, alloc: Allocator) void {
        self.clear(alloc);
        self.calls.deinit(alloc);
        self.* = .{};
    }

    fn add(self: *LiveToolInput, alloc: Allocator, now_ms: i64, id: []const u8, name: []const u8) Allocator.Error!void {
        try self.calls.ensureUnusedCapacity(alloc, 1);
        const owned_id = try alloc.dupe(u8, id);
        errdefer alloc.free(owned_id);
        const owned_name = try alloc.dupe(u8, name);
        self.calls.appendAssumeCapacity(.{ .id = owned_id, .name = owned_name, .sent_at_ms = now_ms });
    }

    fn send(hooks: *const AgentRuntimeDeps, id: []const u8, name: []const u8, arguments: []const u8) void {
        const push = hooks.push_tool_input orelse return;
        push(hooks.ctx, id, name, arguments) catch |err| {
            debug_trace.logf("agent", "live tool input not sent call={s} err={s}", .{ id, @errorName(err) });
        };
    }
};

const Recorder = struct {
    sent: std.ArrayList(u8) = .empty,
    fail: bool = false,

    fn push(raw: *anyopaque, id: []const u8, name: []const u8, arguments: []const u8) anyerror!void {
        const self: *Recorder = @ptrCast(@alignCast(raw));
        try self.sent.print(std.testing.allocator, "{s}:{s}:{s}\n", .{ id, name, arguments });
        if (self.fail) return error.BrokenPipe;
    }

    fn deps(self: *Recorder, tools: []const @import("../../tooling/tool_dispatch.zig").Tool) AgentRuntimeDeps {
        var out: AgentRuntimeDeps = undefined;
        out.ctx = self;
        out.tool_registry = .{ .tools = tools };
        out.push_tool_input = push;
        return out;
    }
};

test "live tool input is held to one send per interval and its last arguments always go out" {
    const alloc = std.testing.allocator;
    var host = @import("../../../builtins/tools.zig").read_file;
    host.name = "draw";
    host.executor_kind = .host;
    const tools = [_]@TypeOf(host){ host, @import("../../../builtins/tools.zig").shell };
    var recorder: Recorder = .{};
    defer recorder.sent.deinit(alloc);
    const hooks = recorder.deps(&tools);
    var live: LiveToolInput = .{};
    defer live.deinit(alloc);

    live.observe(alloc, &hooks, 1000, "a", "draw", "{");
    live.observe(alloc, &hooks, 1010, "a", "draw", "{\"x\"");
    live.observe(alloc, &hooks, 1079, "a", "draw", "{\"x\":");
    live.observe(alloc, &hooks, 1080, "a", "draw", "{\"x\":1");
    live.observe(alloc, &hooks, 1090, "a", "draw", "{\"x\":1}");
    live.observe(alloc, &hooks, 1091, "s", "shell", "{\"command\":\"ls\"}");
    live.observe(alloc, &hooks, 1092, "b", "draw", "{}");
    live.flush(&hooks);
    live.flush(&hooks);
    try std.testing.expectEqualStrings(
        \\a:draw:{
        \\a:draw:{"x":1
        \\a:draw:{"x":1}
        \\b:draw:{}
        \\
    , recorder.sent.items);
}

test "a live tool input that cannot be sent or is not asked for changes nothing" {
    const alloc = std.testing.allocator;
    var host = @import("../../../builtins/tools.zig").read_file;
    host.name = "draw";
    host.executor_kind = .host;
    const tools = [_]@TypeOf(host){host};
    var recorder: Recorder = .{ .fail = true };
    defer recorder.sent.deinit(alloc);
    var hooks = recorder.deps(&tools);
    var live: LiveToolInput = .{};
    defer live.deinit(alloc);
    live.observe(alloc, &hooks, 0, "a", "draw", "{");
    live.observe(alloc, &hooks, 200, "a", "draw", "{}");
    try std.testing.expectEqualStrings("a:draw:{\na:draw:{}\n", recorder.sent.items);
    hooks.push_tool_input = null;
    live.clear(alloc);
    live.observe(alloc, &hooks, 400, "b", "draw", "{}");
    try std.testing.expectEqual(@as(usize, 0), live.calls.items.len);
}
