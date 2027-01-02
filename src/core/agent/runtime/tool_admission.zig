const std = @import("std");
const fmt_rt = @import("../../shared/fmt_rt.zig");
const text_utils = @import("../../shared/text_utils.zig");
const builtin = @import("builtin");
const permission_auto_classifier = @import("../../permissions/auto_classifier.zig");
const command_admission = @import("../../permissions/command_admission.zig");
const permissions = @import("../../permissions/permissions.zig");
const types = @import("../../shared/types.zig");
const pathing = @import("../../workspace/pathing.zig");
const debug_trace = @import("../../shared/debug_trace.zig");
const file_mutation_contract = @import("../../tooling/file_mutation_contract.zig");
const tooling_tool_admission = @import("../../tooling/tool_admission.zig");
const tool_dispatch = @import("../../tooling/tool_dispatch.zig");
const tool_result_errors = @import("../../tooling/tool_result_errors.zig");
const test_builtin_tools = if (builtin.is_test)
    @import("../../../builtins/tools.zig")
else
    struct {};
const io_mod = @import("../../shared/io.zig");
const testing_allocator = @import("../../shared/testing_allocator.zig");

const runtime_deps = @import("deps.zig");
const runtime_tool_contracts = @import("tool_contracts.zig");

const Allocator = std.mem.Allocator;
const PermissionGrant = types.PermissionGrant;
const PermissionMode = types.PermissionMode;
const ToolCall = types.ToolCall;
const ToolPermissionDecision = types.ToolPermissionDecision;
const TraceContext = debug_trace.TraceContext;
const AgentRuntimeDeps = runtime_deps.AgentRuntimeDeps;
const ToolExecutionResult = runtime_tool_contracts.ToolExecutionResult;

const TerminalValidationDigest = [std.crypto.hash.sha2.Sha256.digest_length]u8;
const PermissionActionId = [std.crypto.hash.sha2.Sha256.digest_length]u8;
const max_turn_review_holds: usize = 64;
const max_turn_unavailable_reviews: usize = 64;
const max_consecutive_malformed_argument_batches: usize = 3;

const CachedReviewHold = struct {
    exact_id: PermissionActionId,
    detail: union(enum) {
        caution: struct {
            risk: permission_auto_classifier.Risk,
            rationale: []u8,
        },
        evidence_incomplete,
    },
};

pub const TurnReviewCache = struct {
    holds: std.ArrayList(CachedReviewHold) = .empty,
    /// Unavailable reviews this turn. An unavailable review is no security
    /// judgment, and a reviewer that was down can be back, so the same
    /// action may be reviewed again later in the turn. Each one spent I/O,
    /// so the turn stops reviewing after `max_turn_unavailable_reviews`
    /// (`tests/tla/auto_classifier/ReviewWait.tla` ReviewsAgain, TurnBounded).
    unavailable_reviews: usize = 0,

    pub fn deinit(self: *TurnReviewCache, alloc: Allocator) void {
        for (self.holds.items) |entry| switch (entry.detail) {
            .caution => |caution| alloc.free(caution.rationale),
            .evidence_incomplete => {},
        };
        self.holds.deinit(alloc);
        self.* = .{};
    }

    pub fn remember(
        self: *TurnReviewCache,
        alloc: Allocator,
        call: ToolCall,
        outcome: command_admission.PermissionOutcome,
    ) Allocator.Error!void {
        const denial_reason = outcome.denial_reason orelse return;
        switch (denial_reason) {
            .review_caution, .review_evidence_incomplete => {},
            .review_unavailable => {
                if (outcome.auto_review_failure == null) return;
                if (self.unavailable_reviews < max_turn_unavailable_reviews) self.unavailable_reviews += 1;
                return;
            },
            .user_denied, .auto_denied, .policy_denied, .permission_required => return,
        }
        const exact_id = permissionActionId(call);
        for (self.holds.items) |entry| {
            if (std.mem.eql(u8, &entry.exact_id, &exact_id)) return;
        }
        if (self.holds.items.len == max_turn_review_holds) return;

        switch (denial_reason) {
            .review_caution => {
                const review = outcome.auto_review_result orelse return;
                if (review.decision != .caution) return;
                const rationale = try alloc.dupe(u8, review.rationale);
                errdefer alloc.free(rationale);
                try self.holds.append(alloc, .{
                    .exact_id = exact_id,
                    .detail = .{ .caution = .{
                        .risk = review.risk,
                        .rationale = rationale,
                    } },
                });
            },
            .review_evidence_incomplete => try self.holds.append(alloc, .{
                .exact_id = exact_id,
                .detail = .evidence_incomplete,
            }),
            .user_denied, .auto_denied, .review_unavailable, .policy_denied, .permission_required => unreachable,
        }
    }

    /// Whether the turn may still send an action to the reviewer.
    pub fn reviewAttemptAvailable(self: *const TurnReviewCache) bool {
        return self.unavailable_reviews < max_turn_unavailable_reviews;
    }

    pub fn cached(
        self: *const TurnReviewCache,
        call: ToolCall,
    ) ?command_admission.PermissionOutcome {
        const exact_id = permissionActionId(call);
        for (self.holds.items) |entry| {
            if (!std.mem.eql(u8, &entry.exact_id, &exact_id)) continue;
            return switch (entry.detail) {
                .caution => |caution| .{
                    .decision = .deny,
                    .denial_reason = .review_caution,
                    .auto_review_result = .{
                        .risk = caution.risk,
                        .decision = .caution,
                        .rationale = caution.rationale,
                    },
                },
                .evidence_incomplete => .{
                    .decision = .deny,
                    .denial_reason = .review_evidence_incomplete,
                },
            };
        }
        return null;
    }
};

/// Shows on the host's status line that a safety review waits to try again
/// (`permission_auto_classifier.WaitStatus`), where a model request's
/// recovery shows its own waits. The review runs on the turn's thread.
pub const ReviewWaitLine = struct {
    deps: *const AgentRuntimeDeps,

    pub fn status(self: *ReviewWaitLine) permission_auto_classifier.WaitStatus {
        return .{ .context = self, .show_fn = show, .clear_fn = clear };
    }

    /// Shows the module's status as a model request's is shown: a wait as a
    /// warning with its countdown, and the resend as a live line whose
    /// bullet blinks (`types.RouteRecoveryStatus.fromRecovery`).
    fn show(raw: *anyopaque, planned: permission_auto_classifier.ReviewStatus, attempt: usize) void {
        const self: *ReviewWaitLine = @ptrCast(@alignCast(raw));
        var line = types.RouteRecoveryStatus.fromRecovery(planned, attempt) orelse return clear(raw);
        line.safety_review = true;
        self.deps.push_route_recovery_status(self.deps.ctx, line) catch |err|
            debug_trace.logf("permission", "event=auto_review_wait_status_dropped attempt={d} err={s}", .{ attempt, @errorName(err) });
    }

    fn clear(raw: *anyopaque) void {
        const self: *ReviewWaitLine = @ptrCast(@alignCast(raw));
        self.deps.push_event(self.deps.ctx, .clear_route_recovery_status) catch |err|
            debug_trace.logf("permission", "event=auto_review_wait_status_clear_dropped err={s}", .{@errorName(err)});
    }
};

fn permissionActionId(call: ToolCall) PermissionActionId {
    var hash = std.crypto.hash.sha2.Sha256.init(.{});
    hash.update("vouy.permission-action.v1\x00");
    hash.update(call.name);
    hash.update("\x00");
    hash.update(call.arguments_json);
    return hash.finalResult();
}

const TerminalValidationDigestDecision = struct {
    append_current: bool,
    repeated: bool,
};

fn containsTerminalValidationDigest(
    digests: []const TerminalValidationDigest,
    wanted: TerminalValidationDigest,
) bool {
    for (digests) |digest| {
        if (std.mem.eql(u8, digest[0..], wanted[0..])) return true;
    }
    return false;
}

fn terminalValidationDigestDecision(
    previous: []const TerminalValidationDigest,
    current: []const TerminalValidationDigest,
    digest: TerminalValidationDigest,
) TerminalValidationDigestDecision {
    return .{
        .append_current = !containsTerminalValidationDigest(current, digest),
        .repeated = containsTerminalValidationDigest(previous, digest),
    };
}

pub const TerminalValidationRetryState = struct {
    previous: std.ArrayList(TerminalValidationDigest) = .empty,
    current: std.ArrayList(TerminalValidationDigest) = .empty,
    stop_after_batch: bool = false,

    pub fn deinit(self: *TerminalValidationRetryState, alloc: Allocator) void {
        self.previous.deinit(alloc);
        self.current.deinit(alloc);
        self.* = .{};
    }

    pub fn beginBatch(self: *TerminalValidationRetryState) void {
        self.current.clearRetainingCapacity();
        self.stop_after_batch = false;
    }

    pub fn observe(
        self: *TerminalValidationRetryState,
        alloc: Allocator,
        call: ToolCall,
        model_output: []const u8,
    ) Allocator.Error!void {
        if (!std.mem.eql(u8, call.name, "shell")) return;
        if (try tool_result_errors.inspectTerminalActionFieldCorrection(
            model_output,
        ) == null) return;

        var digest: TerminalValidationDigest = undefined;
        std.crypto.hash.sha2.Sha256.hash(model_output, &digest, .{});
        const decision = terminalValidationDigestDecision(
            self.previous.items,
            self.current.items,
            digest,
        );
        if (decision.append_current) try self.current.append(alloc, digest);
        self.stop_after_batch = self.stop_after_batch or decision.repeated;
    }

    pub fn finishBatch(self: *TerminalValidationRetryState) bool {
        if (self.stop_after_batch) return true;
        const previous = self.previous;
        self.previous = self.current;
        self.current = previous;
        self.current.clearRetainingCapacity();
        return false;
    }
};

/// Model steps in a row in which the same shell call fails, with no file
/// changed in between, before the turn ends. From the second identical
/// failure on, the model is told not to retry unchanged
/// (`appendToolResultContent` in tool_batch.zig), so the third means it
/// ignored that.
const max_unchanged_shell_failure_steps: u32 = 3;

/// Ends a turn when the same shell call keeps failing while nothing changes.
/// A shell call is the same when its arguments are. A step that changes a
/// file starts every streak over, because rerunning a command after an edit
/// is a new attempt, not a repeat
/// (`tests/tla/shell_command/FailureStreak.tla` EditedRetryContinues,
/// BlindLoopBounded).
pub const ShellExecutionFailureRetryState = struct {
    const Streak = struct {
        digest: TerminalValidationDigest,
        steps: u32,
    };

    /// The previous step's failed shell calls, with their streaks.
    previous: std.ArrayList(Streak) = .empty,
    /// This step's failed shell calls; `steps` is set by `finishBatch`.
    current: std.ArrayList(Streak) = .empty,

    pub fn deinit(self: *ShellExecutionFailureRetryState, alloc: Allocator) void {
        self.previous.deinit(alloc);
        self.current.deinit(alloc);
        self.* = .{};
    }

    pub fn beginBatch(self: *ShellExecutionFailureRetryState) void {
        self.current.clearRetainingCapacity();
    }

    pub fn observe(
        self: *ShellExecutionFailureRetryState,
        alloc: Allocator,
        call: ToolCall,
        execution: ToolExecutionResult,
    ) Allocator.Error!void {
        if (!std.mem.eql(u8, call.name, "shell") or execution.status != .failure) {
            return;
        }
        var hash = std.crypto.hash.sha2.Sha256.init(.{});
        hash.update("vo.uyell-execution-failure.v1\x00");
        hash.update(call.arguments_json);
        const digest = hash.finalResult();
        if (findStreak(self.current.items, digest) != null) return;
        try self.current.append(alloc, .{ .digest = digest, .steps = 0 });
    }

    /// Ends the step and returns whether the turn should end. `files_changed`
    /// is whether the step wrote or edited a file successfully.
    pub fn finishBatch(self: *ShellExecutionFailureRetryState, files_changed: bool) bool {
        var stop = false;
        for (self.current.items) |*streak| {
            const before: u32 = if (files_changed)
                0
            else if (findStreak(self.previous.items, streak.digest)) |previous|
                previous.steps
            else
                0;
            streak.steps = before +| 1;
            stop = stop or streak.steps >= max_unchanged_shell_failure_steps;
        }
        std.mem.swap(std.ArrayList(Streak), &self.previous, &self.current);
        self.current.clearRetainingCapacity();
        return stop;
    }

    fn findStreak(streaks: []const Streak, digest: TerminalValidationDigest) ?Streak {
        for (streaks) |streak| {
            if (std.mem.eql(u8, &streak.digest, &digest)) return streak;
        }
        return null;
    }
};

/// Turn-scoped tracker that detects the same tool call (name + arguments)
/// failing repeatedly, as well as repeated invalid-tool or schema errors
/// across consecutive steps. The batch-scoped shell retry states above cannot
/// see degenerate loops on non-shell tools or loops that alternate single-call
/// steps (a read between two identical failing edits never produces an
/// all-failed batch), so repeat detection lives at turn scope.
pub const IdenticalFailureEscalationState = struct {
    pub const max_identical_failures_before_stop: u32 = 3;
    pub const max_consecutive_invalid_tool_steps: u32 = 3;

    pub const StopReason = enum {
        none,
        repeated_identical_failure,
        repeated_invalid_tool_or_schema,
    };

    const FailureCount = struct {
        digest: [32]u8,
        count: u32,
        output_hash: u64 = 0,
        same_output: u32 = 0,
    };

    counts: std.ArrayList(FailureCount) = .empty,
    batch_hit_stop_threshold: bool = false,
    batch_saw_invalid_tool_error: bool = false,
    batch_saw_success: bool = false,
    consecutive_invalid_tool_steps: u32 = 0,

    pub fn deinit(self: *IdenticalFailureEscalationState, alloc: Allocator) void {
        self.counts.deinit(alloc);
        self.* = .{};
    }

    pub fn beginBatch(self: *IdenticalFailureEscalationState) void {
        self.batch_hit_stop_threshold = false;
        self.batch_saw_invalid_tool_error = false;
        self.batch_saw_success = false;
    }

    /// Forgets every count. A changed file makes the same call a new attempt:
    /// running the tests again after an edit is how a fix is checked, and a
    /// note against it sends the model looking for other commands.
    pub fn filesChanged(self: *IdenticalFailureEscalationState) void {
        self.counts.clearRetainingCapacity();
        self.batch_hit_stop_threshold = false;
        self.consecutive_invalid_tool_steps = 0;
    }

    fn failureDigest(call: ToolCall) [32]u8 {
        var hash = std.crypto.hash.sha2.Sha256.init(.{});
        hash.update("vouy.identical-failure.v1\x00");
        hash.update(call.name);
        hash.update("\x00");
        hash.update(call.arguments_json);
        return hash.finalResult();
    }

    /// Records a failed execution and returns how many times this exact call
    /// has failed this turn, including the current one. Successes and
    /// provider-supplied results return 0: they never escalate and never
    /// disturb an existing count.
    pub fn observe(
        self: *IdenticalFailureEscalationState,
        alloc: Allocator,
        call: ToolCall,
        failed: bool,
    ) Allocator.Error!u32 {
        if (call.provider_result != null) return 0;
        if (!failed) {
            self.batch_saw_success = true;
            return 0;
        }
        const digest = failureDigest(call);
        for (self.counts.items) |*item| {
            if (std.mem.eql(u8, item.digest[0..], digest[0..])) {
                item.count += 1;
                return item.count;
            }
        }
        try self.counts.append(alloc, .{ .digest = digest, .count = 1 });
        return 1;
    }

    /// Records a tool call outcome together with its model-visible output so
    /// repeated invalid-tool/schema errors are tracked even when arguments
    /// vary slightly between retries.
    pub fn observeOutcome(
        self: *IdenticalFailureEscalationState,
        alloc: Allocator,
        call: ToolCall,
        failed: bool,
        model_output: []const u8,
    ) Allocator.Error!u32 {
        const count = try self.observe(alloc, call, failed);
        if (count == 0) return 0;
        self.observeError(call, model_output);
        if (isRefusedCall(call, model_output)) self.batch_saw_invalid_tool_error = true;
        return count;
    }

    fn observeError(self: *IdenticalFailureEscalationState, call: ToolCall, model_output: []const u8) void {
        const digest = failureDigest(call);
        const output_hash = std.hash.Wyhash.hash(0, model_output);
        for (self.counts.items) |*item| {
            if (!std.mem.eql(u8, item.digest[0..], digest[0..])) continue;
            item.same_output = if (item.same_output > 0 and item.output_hash == output_hash) item.same_output +| 1 else 1;
            item.output_hash = output_hash;
            if (item.same_output >= max_identical_failures_before_stop) self.batch_hit_stop_threshold = true;
            return;
        }
    }

    /// Ends the step and decides whether a deterministic loop breaker should
    /// stop the turn. A step that changed a file or succeeded on any tool call
    /// never triggers a blind-retry stop.
    pub fn finishBatch(self: *IdenticalFailureEscalationState, files_changed: bool) StopReason {
        if (files_changed) {
            self.filesChanged();
            return .none;
        }
        if (self.batch_hit_stop_threshold and !self.batch_saw_success) {
            return .repeated_identical_failure;
        }
        if (self.batch_saw_invalid_tool_error and !self.batch_saw_success) {
            self.consecutive_invalid_tool_steps +|= 1;
            if (self.consecutive_invalid_tool_steps >= max_consecutive_invalid_tool_steps) {
                return .repeated_invalid_tool_or_schema;
            }
        } else if (self.batch_saw_success) {
            self.consecutive_invalid_tool_steps = 0;
        }
        return .none;
    }
};

fn isRefusedCall(call: ToolCall, model_output: []const u8) bool {
    if (std.mem.eql(u8, call.name, "shell")) return std.mem.find(u8, model_output[0..@min(model_output.len, 512)], "invalid_shell_request") != null;
    return isInvalidToolOrSchemaError(model_output);
}

/// Returns true when `model_output` reports an unknown tool name.
pub fn isUnknownToolFailureOutput(model_output: []const u8) bool {
    return std.mem.startsWith(u8, model_output, "unknown tool:");
}

/// Returns true when `model_output` looks like an invalid tool name, missing
/// required parameter, or argument schema validation error.
pub fn isInvalidToolOrSchemaError(model_output: []const u8) bool {
    if (isUnknownToolFailureOutput(model_output)) return true;
    const probe = model_output[0..@min(model_output.len, 512)];
    const needles = [_][]const u8{
        "invalid arguments",
        "invalid_arguments",
        "missing required",
        "unknown field",
        "unexpected field",
        "not registered",
        "tool schema",
        "input schema",
        "parameter schema",
        "malformed arguments",
        "must be a ",
        "must be an ",
    };
    for (needles) |needle| {
        if (containsAsciiIgnoreCase(probe, needle)) return true;
    }
    return false;
}

fn containsAsciiIgnoreCase(haystack: []const u8, needle: []const u8) bool {
    if (needle.len == 0 or needle.len > haystack.len) return false;
    var i: usize = 0;
    while (i + needle.len <= haystack.len) : (i += 1) {
        if (std.ascii.eqlIgnoreCase(haystack[i .. i + needle.len], needle)) return true;
    }
    return false;
}

fn normalizeToolNameForMatch(raw: []const u8, buf: []u8) []const u8 {
    var len: usize = 0;
    for (raw) |ch| {
        if (ch == '_' or ch == '-' or ch == ' ') continue;
        if (len >= buf.len) break;
        buf[len] = std.ascii.toLower(ch);
        len += 1;
    }
    return buf[0..len];
}

fn boundedLevenshtein(a: []const u8, b: []const u8) usize {
    const max_len = 64;
    const alen = @min(a.len, max_len);
    const blen = @min(b.len, max_len);
    if (alen == 0) return blen;
    if (blen == 0) return alen;
    var prev: [max_len + 1]usize = undefined;
    var curr: [max_len + 1]usize = undefined;
    for (0..blen + 1) |j| prev[j] = j;
    for (0..alen) |i| {
        curr[0] = i + 1;
        for (0..blen) |j| {
            const cost: usize = if (a[i] == b[j]) 0 else 1;
            const del = prev[j + 1] + 1;
            const ins = curr[j] + 1;
            const sub = prev[j] + cost;
            curr[j + 1] = @min(@min(del, ins), sub);
        }
        @memcpy(prev[0 .. blen + 1], curr[0 .. blen + 1]);
    }
    return prev[blen];
}

fn registryHasVisibleTool(registry: tool_dispatch.Registry, name: []const u8) ?[]const u8 {
    for (registry.tools) |tool| {
        if (!tool.model_visible) continue;
        if (std.mem.eql(u8, tool.name, name)) return tool.name;
    }
    return null;
}

/// Finds the closest valid declared tool name for a hallucinated or mistyped
/// `requested` tool name across built-in `registry` and `dynamic_names`.
pub fn findClosestToolName(
    requested: []const u8,
    registry: tool_dispatch.Registry,
    dynamic_names: []const []const u8,
) ?[]const u8 {
    const trimmed = std.mem.trim(u8, requested, " \t\r\n");
    if (trimmed.len == 0) return null;

    var req_buf: [64]u8 = undefined;
    const norm_req = normalizeToolNameForMatch(trimmed, &req_buf);
    if (norm_req.len == 0) return null;

    const Alias = struct { alias: []const u8, canonical: []const u8 };
    const common_aliases = [_]Alias{
        .{ .alias = "bash", .canonical = "shell" },
        .{ .alias = "runcommand", .canonical = "shell" },
        .{ .alias = "runshell", .canonical = "shell" },
        .{ .alias = "exec", .canonical = "shell" },
        .{ .alias = "execute", .canonical = "shell" },
        .{ .alias = "terminal", .canonical = "shell" },
        .{ .alias = "cmd", .canonical = "shell" },
        .{ .alias = "command", .canonical = "shell" },
        .{ .alias = "read", .canonical = "read_file" },
        .{ .alias = "viewfile", .canonical = "read_file" },
        .{ .alias = "openfile", .canonical = "read_file" },
        .{ .alias = "getfile", .canonical = "read_file" },
        .{ .alias = "cat", .canonical = "read_file" },
        .{ .alias = "edit", .canonical = "edit_file" },
        .{ .alias = "patchfile", .canonical = "edit_file" },
        .{ .alias = "replaceinfile", .canonical = "edit_file" },
        .{ .alias = "modifyfile", .canonical = "edit_file" },
        .{ .alias = "strreplace", .canonical = "edit_file" },
        .{ .alias = "write", .canonical = "write_file" },
        .{ .alias = "createfile", .canonical = "write_file" },
        .{ .alias = "savefile", .canonical = "write_file" },
        .{ .alias = "grep", .canonical = "grep_files" },
        .{ .alias = "search", .canonical = "grep_files" },
        .{ .alias = "searchfiles", .canonical = "grep_files" },
        .{ .alias = "ripgrep", .canonical = "grep_files" },
        .{ .alias = "rg", .canonical = "grep_files" },
        .{ .alias = "findinfiles", .canonical = "grep_files" },
        .{ .alias = "glob", .canonical = "glob_files" },
        .{ .alias = "findfiles", .canonical = "glob_files" },
        .{ .alias = "listfiles", .canonical = "glob_files" },
        .{ .alias = "listdir", .canonical = "glob_files" },
        .{ .alias = "ls", .canonical = "glob_files" },
        .{ .alias = "fetch", .canonical = "web_fetch" },
        .{ .alias = "httpget", .canonical = "web_fetch" },
        .{ .alias = "geturl", .canonical = "web_fetch" },
        .{ .alias = "searchweb", .canonical = "web_search" },
    };
    for (common_aliases) |entry| {
        if (std.mem.eql(u8, norm_req, entry.alias)) {
            if (registryHasVisibleTool(registry, entry.canonical)) |found| return found;
        }
    }

    var best_name: ?[]const u8 = null;
    var best_dist: usize = std.math.maxInt(usize);
    var best_len_diff: usize = std.math.maxInt(usize);
    const max_dist: usize = @min(@as(usize, 4), @max(@as(usize, 2), norm_req.len / 2));

    var cand_buf: [64]u8 = undefined;
    for (registry.tools) |tool| {
        if (!tool.model_visible) continue;
        const norm_cand = normalizeToolNameForMatch(tool.name, &cand_buf);
        if (norm_cand.len == 0) continue;
        const dist = boundedLevenshtein(norm_req, norm_cand);
        const len_diff = if (norm_req.len >= norm_cand.len) norm_req.len - norm_cand.len else norm_cand.len - norm_req.len;
        if (dist <= max_dist and (dist < best_dist or (dist == best_dist and len_diff < best_len_diff))) {
            best_dist = dist;
            best_len_diff = len_diff;
            best_name = tool.name;
        }
    }
    for (dynamic_names) |dyn_name| {
        const norm_cand = normalizeToolNameForMatch(dyn_name, &cand_buf);
        if (norm_cand.len == 0) continue;
        const dist = boundedLevenshtein(norm_req, norm_cand);
        const len_diff = if (norm_req.len >= norm_cand.len) norm_req.len - norm_cand.len else norm_cand.len - norm_req.len;
        if (dist <= max_dist and (dist < best_dist or (dist == best_dist and len_diff < best_len_diff))) {
            best_dist = dist;
            best_len_diff = len_diff;
            best_name = dyn_name;
        }
    }
    return best_name;
}

/// Appends a crisp, actionable closest-tool-name correction hint when a tool
/// failed with `"unknown tool: ..."`. Returns `raw_output` unchanged otherwise.
pub fn enrichUnknownToolOutput(
    alloc: Allocator,
    raw_output: []const u8,
    requested_name: []const u8,
    registry: tool_dispatch.Registry,
    dynamic_names: []const []const u8,
) Allocator.Error![]const u8 {
    if (!isUnknownToolFailureOutput(raw_output)) return raw_output;
    if (std.mem.find(u8, raw_output, "Did you mean") != null) return raw_output;
    if (findClosestToolName(requested_name, registry, dynamic_names)) |closest| {
        return fmt_rt.allocPrint(
            alloc,
            "{s}\nDid you mean `{s}`? Retry using that exact declared tool name.",
            .{ raw_output, closest },
        );
    }
    return fmt_rt.allocPrint(
        alloc,
        "{s}\nThis tool is not declared in the current session. Use only tools from the declared tool schema.",
        .{raw_output},
    );
}

/// Appends escalation guidance to a repeated identical failure's
/// model-visible output. Guidance only: the tool already ran, and the model
/// keeps authority for retrying with changed arguments.
pub fn appendIdenticalFailureEscalation(
    alloc: Allocator,
    model_output: []const u8,
    failure_count: u32,
) Allocator.Error![]const u8 {
    if (isInvalidToolOrSchemaError(model_output)) {
        return fmt_rt.allocPrint(
            alloc,
            "{s}\n\nThis exact call has already failed {d} times this turn with the same arguments. Do not retry it unchanged. Inspect the declared tool name and parameter schema before calling again, or choose a different approach.",
            .{ model_output, failure_count },
        );
    }
    return fmt_rt.allocPrint(
        alloc,
        "{s}\n\nThis exact call has already failed {d} times this turn with the same arguments. Do not retry it unchanged.",
        .{ model_output, failure_count },
    );
}

pub const MalformedArgumentsRetryState = struct {
    consecutive_malformed_batches: usize = 0,
    current_call_count: usize = 0,
    current_malformed_count: usize = 0,

    pub fn beginBatch(self: *MalformedArgumentsRetryState) void {
        self.current_call_count = 0;
        self.current_malformed_count = 0;
    }

    pub fn observe(self: *MalformedArgumentsRetryState, call: ToolCall) void {
        self.current_call_count += 1;
        if (call.argument_integrity == .valid) return;
        self.current_malformed_count += 1;
    }

    pub fn finishBatch(self: *MalformedArgumentsRetryState) bool {
        const all_malformed = self.current_call_count > 0 and
            self.current_call_count == self.current_malformed_count;
        if (!all_malformed) {
            self.consecutive_malformed_batches = 0;
            return false;
        }
        if (self.consecutive_malformed_batches < max_consecutive_malformed_argument_batches) {
            self.consecutive_malformed_batches += 1;
        }
        return self.consecutive_malformed_batches == max_consecutive_malformed_argument_batches;
    }
};

/// Human denials retained only for the current agent turn. Entries use the
/// canonical external file action rather than the provider's tool-call ID.
pub const TurnFileMutationDenials = struct {
    identities: std.ArrayList(
        tooling_tool_admission.FileMutationActionIdentity,
    ) = .empty,

    pub noinline fn deinit(self: *TurnFileMutationDenials, alloc: Allocator) void {
        self.identities.deinit(alloc);
        self.* = .{};
    }

    pub fn rememberHumanDenial(
        self: *TurnFileMutationDenials,
        alloc: Allocator,
        identity: tooling_tool_admission.FileMutationActionIdentity,
        outcome: command_admission.PermissionOutcome,
    ) Allocator.Error!void {
        const reason = outcome.denial_reason orelse
            outcome.decision.denialReason() orelse return;
        if (outcome.decision != .deny or reason != .user_denied) return;
        if (self.preservedOutcome(identity) != null) return;
        try self.identities.append(alloc, identity);
    }

    pub fn preservedOutcome(
        self: TurnFileMutationDenials,
        identity: tooling_tool_admission.FileMutationActionIdentity,
    ) ?command_admission.PermissionOutcome {
        for (self.identities.items) |denied| {
            if (denied.eql(identity)) {
                return .{
                    .decision = .deny,
                    .denial_reason = .user_denied,
                };
            }
        }
        return null;
    }
};

pub fn deferVisibleLifecycleUntilAfterPermission(tool_name: []const u8) bool {
    return std.mem.eql(u8, tool_name, "web_fetch") or
        file_mutation_contract.isToolName(tool_name);
}

pub fn deferCapturedCommandLifecycleForAutoPermissionNotice(
    registry: tool_dispatch.Registry,
    arena: Allocator,
    call: ToolCall,
    permission_mode: PermissionMode,
    interactive_presentation: bool,
) !bool {
    return interactive_presentation and
        permission_mode == .auto and
        try tooling_tool_admission.callUsesCommandAuthority(
            registry,
            arena,
            call,
        );
}

/// The review schema for the advertised dynamic tool named `name`, or null
/// when none has that name. The caller owns the returned slice.
fn dynamicToolReviewSchema(
    arena: Allocator,
    advertised_dynamic_tools: []const @import("../stream_provider.zig").DynamicFunctionTool,
    name: []const u8,
) Allocator.Error!?[]u8 {
    for (advertised_dynamic_tools) |tool| {
        if (!std.mem.eql(u8, tool.name, name)) continue;
        var input: std.Io.Writer.Allocating = .init(arena);
        defer input.deinit();
        text_utils.writeJsonCompact(tool.input_schema, &input.writer) catch |err| switch (err) {
            error.WriteFailed => return error.OutOfMemory,
        };
        const schema_json = @import("../../tooling/model_tool_schema.zig").dynamicFunctionSchemaJsonAlloc(arena, tool.name, tool.description, input.written()) catch |err| switch (err) {
            error.OutOfMemory, error.WriteFailed => return error.OutOfMemory,
        };
        return schema_json;
    }
    return null;
}

pub fn requestToolPermissionTraced(
    hooks: *const AgentRuntimeDeps,
    arena: Allocator,
    call: ToolCall,
    review_turn: permission_auto_classifier.ReviewTurnContext,
    mode: PermissionMode,
    local_grants: []const PermissionGrant,
    live_authority: ?runtime_tool_contracts.LiveToolAuthority,
    revalidation: ?runtime_tool_contracts.LivePermissionRevalidation,
    advertised_dynamic_tool_names: []const []const u8,
    advertised_dynamic_tools: []const @import("../stream_provider.zig").DynamicFunctionTool,
    workspace_root: []const u8,
    ctx: TraceContext,
) !command_admission.PermissionOutcome {
    const target_class = classifyPermissionTarget(hooks, arena, call, advertised_dynamic_tool_names, workspace_root);
    tracePermissionRequest(call, mode, local_grants.len, target_class, ctx);
    const review_schema = try dynamicToolReviewSchema(arena, advertised_dynamic_tools, call.name);
    if (hooks.observer) |observer| observer.emit(.{ .permission_start = call });
    var observed_review = review_turn;
    observed_review.observer = hooks.observer;
    const outcome = hooks.request_tool_permission(hooks.ctx, arena, call, observed_review, mode, local_grants, live_authority, revalidation, advertised_dynamic_tool_names, review_schema) catch |err| {
        if (hooks.observer) |observer| observer.emit(.{ .permission_end = .{ .call = call, .error_name = @errorName(err) } });
        return permissionErrorOutcome(arena, call, mode, err, target_class, ctx);
    };
    if (hooks.observer) |observer| observer.emit(.{ .permission_end = .{ .call = call, .decision = outcome.decision } });
    tracePermissionOutcome(call, mode, local_grants.len, target_class, ctx, outcome);
    return outcome;
}

pub fn requestPreparedFileMutationPermissionTraced(
    hooks: *const AgentRuntimeDeps,
    arena: Allocator,
    call: ToolCall,
    prepared: *tooling_tool_admission.PreparedFileMutationCall,
    review_turn: permission_auto_classifier.ReviewTurnContext,
    mode: PermissionMode,
    local_grants: []const PermissionGrant,
    live_authority: ?runtime_tool_contracts.LiveToolAuthority,
    advertised_dynamic_tool_names: []const []const u8,
    workspace_root: []const u8,
    ctx: TraceContext,
) !command_admission.PermissionOutcome {
    const target_class = classifyPermissionTarget(hooks, arena, call, advertised_dynamic_tool_names, workspace_root);
    tracePermissionRequest(call, mode, local_grants.len, target_class, ctx);
    const request = hooks.request_prepared_file_mutation_permission orelse {
        return permissionErrorOutcome(
            arena,
            call,
            mode,
            error.PreparedFileMutationPermissionUnavailable,
            target_class,
            ctx,
        );
    };
    if (hooks.observer) |observer| observer.emit(.{ .permission_start = call });
    var observed_review = review_turn;
    observed_review.observer = hooks.observer;
    const outcome = request(hooks.ctx, arena, call, prepared, observed_review, mode, local_grants, live_authority, advertised_dynamic_tool_names) catch |err| {
        if (hooks.observer) |observer| observer.emit(.{ .permission_end = .{ .call = call, .error_name = @errorName(err) } });
        return permissionErrorOutcome(arena, call, mode, err, target_class, ctx);
    };
    if (hooks.observer) |observer| observer.emit(.{ .permission_end = .{ .call = call, .decision = outcome.decision } });
    tracePermissionOutcome(call, mode, local_grants.len, target_class, ctx, outcome);
    return outcome;
}

fn tracePermissionRequest(
    call: ToolCall,
    mode: PermissionMode,
    local_grant_count: usize,
    target_class: []const u8,
    ctx: TraceContext,
) void {
    debug_trace.eventf("permission", "before_permission_wait", ctx, "call_id={s} tool_name={s} permission_mode={s} local_grants={d} outside_workspace={s}", .{ call.id, call.name, @tagName(mode), local_grant_count, target_class });
    debug_trace.eventf("permission", "permission_requested", ctx, "call_id={s} tool_name={s} permission_mode={s} outside_workspace={s}", .{ call.id, call.name, @tagName(mode), target_class });
}

fn permissionErrorOutcome(
    arena: Allocator,
    call: ToolCall,
    mode: PermissionMode,
    err: anyerror,
    target_class: []const u8,
    ctx: TraceContext,
) anyerror!command_admission.PermissionOutcome {
    if (try tooling_tool_admission.permissionTargetResolutionFailureMessageTexts(arena, call, err)) |failure| {
        debug_trace.eventf("permission", "permission_target_resolution_error", ctx, "call_id={s} tool_name={s} permission_mode={s} err={s} outside_workspace={s} approval_source=tool_layer", .{ call.id, call.name, @tagName(mode), @errorName(err), target_class });
        return .{ .tool_failure = failure.model, .display_output = failure.display };
    }
    debug_trace.eventf("permission", "permission_error", ctx, "call_id={s} tool_name={s} permission_mode={s} err={s} outside_workspace={s}", .{ call.id, call.name, @tagName(mode), @errorName(err), target_class });
    return err;
}

fn tracePermissionOutcome(
    call: ToolCall,
    mode: PermissionMode,
    local_grant_count: usize,
    target_class: []const u8,
    ctx: TraceContext,
    outcome: command_admission.PermissionOutcome,
) void {
    const source = permissionOutcomeSource(outcome, mode, local_grant_count);
    if (outcome.tool_failure) |failure| {
        debug_trace.eventf("permission", "after_permission_decision", ctx, "call_id={s} tool_name={s} permission_mode={s} decision=tool_failure approval_source={s} outside_workspace={s} model_output_bytes={d}", .{ call.id, call.name, @tagName(mode), source, target_class, failure.len });
        debug_trace.eventf("permission", "permission_decision", ctx, "call_id={s} tool_name={s} permission_mode={s} decision=tool_failure approval_source={s} outside_workspace={s}", .{ call.id, call.name, @tagName(mode), source, target_class });
    } else {
        debug_trace.eventf("permission", "after_permission_decision", ctx, "call_id={s} tool_name={s} permission_mode={s} decision={s} approval_source={s} outside_workspace={s}", .{ call.id, call.name, @tagName(mode), permissionDecisionName(outcome.decision), source, target_class });
        debug_trace.eventf("permission", "permission_decision", ctx, "call_id={s} tool_name={s} permission_mode={s} decision={s} approval_source={s} outside_workspace={s}", .{ call.id, call.name, @tagName(mode), permissionDecisionName(outcome.decision), source, target_class });
    }
}

fn classifyPermissionTarget(hooks: *const AgentRuntimeDeps, arena: Allocator, call: ToolCall, advertised_dynamic_tool_names: []const []const u8, workspace_root: []const u8) []const u8 {
    if (file_mutation_contract.isToolName(call.name)) return "unknown";
    const target = hooks.permission_target_for_call(hooks.ctx, arena, call, advertised_dynamic_tool_names) catch |err| {
        return if (err == error.PathOutsideWorkspace) "true" else "unknown";
    };
    const path_part = if (std.mem.find(u8, target, "::")) |sep| target[0..sep] else target;
    if (!std.Io.Dir.path.isAbsolute(path_part)) return "not_path";
    return if (pathing.pathInside(workspace_root, path_part)) "false" else "true";
}

fn permissionOutcomeSource(
    outcome: command_admission.PermissionOutcome,
    mode: PermissionMode,
    local_grant_count: usize,
) []const u8 {
    if (outcome.tool_failure != null) return "tool_failure";
    if (outcome.decision.isDenied()) return "denied";
    if (outcome.execution_authority) |authority| {
        switch (authority) {
            .ordinary => {},
            .run_command => |command_authority| switch (command_authority) {
                .direct_only => return "direct_only",
                .shell_allowed => |shell| return @tagName(shell.source),
            },
            .file_mutation => return "file_mutation",
            .vision_paths => return "vision_paths",
        }
    }
    if (local_grant_count > 0) return "session_grant_or_rule";
    return switch (mode) {
        .auto => "auto_or_rule",
        .ask => "interactive_or_rule",
        .yolo => "yolo",
    };
}

pub noinline fn permissionDeniedStatusLabel(reason: types.ToolPermissionDenialReason) []const u8 {
    return switch (reason) {
        .user_denied => "Denied",
        .auto_denied => "Denied by auto agent",
        .review_caution => "Safety caution",
        .review_evidence_incomplete => "Review evidence incomplete",
        .review_unavailable => "Review unavailable",
        .policy_denied => "Denied",
        .permission_required => "Permission required",
    };
}

fn permissionDecisionName(decision: ToolPermissionDecision) []const u8 {
    return @tagName(decision);
}

/// Adds `grant` unless one already there covers it. An MCP tool's grant, and
/// an open's (`mcp_select_tool`), names an exact identity, and a server or
/// tool name can hold any byte, so it is covered only by the same grant
/// (`permissions.mcpGrantMatch`), never by one read as a pattern.
fn appendLocalGrant(arena: Allocator, grants: *std.ArrayList(PermissionGrant), grant: PermissionGrant) !void {
    const covered = if (types.isMcpToolName(grant.tool_name))
        permissions.mcpGrantMatch(grants.items, grant.tool_name, grant.target_path) != null
    else
        permissions.sessionGrantAllowed(grants.items, grant.tool_name, grant.target_path);
    if (covered) return;
    try grants.append(arena, grant);
}

/// The grants keep `shell_epoch`, the epoch the answer was given in, not the
/// epoch current when they are recorded.
pub fn applyInitialSessionGrants(
    hooks: *const AgentRuntimeDeps,
    arena: Allocator,
    local_grants: *std.ArrayList(PermissionGrant),
    workspace_root: []const u8,
    asked_call: ToolCall,
    mcp_permission: ?types.McpPermission,
    target_path: []const u8,
    shell_epoch: u64,
) !void {
    // The grant names an MCP tool by the permission name admission judged
    // it by (`PermissionOutcome.mcp_permission`), never its alias.
    var call = asked_call;
    if (call.mcp_permission == null) call.mcp_permission = mcp_permission;
    const grants = try tooling_tool_admission.suggestedSessionGrantsForCall(
        workspace_root,
        hooks.tool_registry,
        arena,
        call,
        target_path,
        shell_epoch,
    );
    for (grants) |grant| {
        try appendLocalGrant(arena, local_grants, grant);
        try propagateGrant(hooks, grant);
    }
}

pub fn applyFrozenFileMutationSessionGrants(
    arena: Allocator,
    hooks: *const AgentRuntimeDeps,
    local_grants: *std.ArrayList(PermissionGrant),
    frozen_grants: []const PermissionGrant,
    shell_epoch: u64,
) !void {
    for (frozen_grants) |frozen| {
        var grant = frozen;
        grant.shell_epoch = shell_epoch;
        const existed = permissions.sessionGrantAllowed(
            local_grants.items,
            grant.tool_name,
            grant.target_path,
        );
        try appendLocalGrant(arena, local_grants, grant);
        if (!existed) try propagateGrant(hooks, grant);
    }
}

fn appendFrozenFileMutationGrants(
    arena: Allocator,
    grants: *std.ArrayList(PermissionGrant),
    frozen_grants: []const PermissionGrant,
) !void {
    for (frozen_grants) |grant| {
        try appendLocalGrant(arena, grants, grant);
    }
}

pub fn appendOnceFileMutationExecutionGrants(
    arena: Allocator,
    grants: *std.ArrayList(PermissionGrant),
    file_auth: file_mutation_contract.FileExecutionAuthorization,
    shell_epoch: u64,
) !void {
    // Prefer exact recorded approved_once_grants first (defense-in-depth so a
    // .once execution never falls through to a wider directory grant_offer).
    const once_grants: []const PermissionGrant = if (file_auth.approved_once_grants.len > 0)
        file_auth.approved_once_grants
    else if (file_auth.read_disclosure_required and
        file_auth.approval_intent == .equality_disclosure)
        try tooling_tool_admission.exactTargetReadGrants(
            arena,
            file_auth.policy_targets,
            shell_epoch,
        )
    else if (file_auth.grant_offer) |offer| blk: {
        debug_trace.logf(
            "permission",
            "event=file_once_grants_fallback tool_name={s} exact_grants=0 offer_grants={d} reason=no_exact_grants_recorded",
            .{ fileMutationToolName(file_auth.input), offer.grants.len },
        );
        break :blk offer.grants;
    } else return;
    try appendFrozenFileMutationGrants(arena, grants, once_grants);
}

fn fileMutationToolName(input: file_mutation_contract.FileMutationInput) []const u8 {
    return switch (input) {
        .write => "write_file",
        .edit => "edit_file",
    };
}

fn propagateGrant(hooks: *const AgentRuntimeDeps, grant: PermissionGrant) !void {
    try hooks.propagate_grant(hooks.ctx, grant.tool_name, grant.target_path, grant.shell_epoch);
    try pushGrantEvent(hooks, std.heap.c_allocator, grant);
}

/// Pushes a copy of `grant` as a worker event. `alloc` is the allocator
/// `push_event` frees the event with.
fn pushGrantEvent(hooks: *const AgentRuntimeDeps, alloc: Allocator, grant: PermissionGrant) !void {
    try hooks.push_event(hooks.ctx, .{ .session_grant = try types.dupePermissionGrant(alloc, grant) });
}

pub fn registeredToolValidationFailure(hooks: *const AgentRuntimeDeps, arena: Allocator, call: ToolCall) !?ToolExecutionResult {
    const texts = try toolCallValidationTexts(hooks, arena, call);
    return switch (texts.result) {
        .not_registered, .valid => null,
        .failure => |reason| .{
            .model_output = reason,
            .display_output = texts.display_output,
            .status = .failure,
        },
    };
}

pub fn toolCallValidationTexts(
    hooks: *const AgentRuntimeDeps,
    arena: Allocator,
    call: ToolCall,
) !runtime_tool_contracts.ToolCallValidationTexts {
    if (call.provider_result != null) return .{ .result = .{ .valid = .{} } };
    const validate_texts = hooks.validate_tool_call_texts orelse return .{ .result = .{ .valid = .{} } };
    return validate_texts(hooks.ctx, arena, call);
}

pub fn toolAvailabilityFailure(hooks: *const AgentRuntimeDeps, arena: Allocator, call: ToolCall) !?ToolExecutionResult {
    if (call.provider_result != null) return null;
    const check = hooks.check_tool_availability orelse return null;
    const reason = try check(hooks.ctx, arena, call) orelse return null;
    return .{ .model_output = reason, .status = .failure };
}

pub noinline fn recordRejectedToolCall(
    deps: *const AgentRuntimeDeps,
    arena: Allocator,
    call: ToolCall,
    model_output: []const u8,
    display_output: ?[]const u8,
    command_result_json: ?[]const u8,
) !void {
    const record = deps.record_tool_call_rejected orelse return;
    try record(deps.ctx, arena, call, model_output, display_output, command_result_json);
}

/// Records a call that failed the tool's own preflight or content checks
/// (for example a file-mutation prepare that found no matching old_string).
/// These are tool failures in diagnostics, not permission rejections.
pub noinline fn recordFailedToolCall(
    deps: *const AgentRuntimeDeps,
    arena: Allocator,
    call: ToolCall,
    model_output: []const u8,
    display_output: ?[]const u8,
    command_result_json: ?[]const u8,
) !void {
    const record = deps.record_tool_call_failed orelse return;
    try record(deps.ctx, arena, call, model_output, display_output, command_result_json);
}

/// Runs the folder offer fallback for one file mutation. It checks that the
/// offer's grants are appended, and that the trace names the tool and holds no path.
fn expectGrantOfferFallbackTrace(
    input: file_mutation_contract.FileMutationInput,
    tool_name: []const u8,
    other_tool_name: []const u8,
) !void {
    const target_path = "/workspace/secret.txt";
    var arena_state = std.heap.ArenaAllocator.init(std.testing.allocator);
    defer arena_state.deinit();
    const arena = arena_state.allocator();
    var tmp = std.testing.tmpDir(.{});
    defer tmp.cleanup();
    const root = try io_mod.dirRealpathAlloc(arena, tmp.dir, ".");
    const trace_path = try std.Io.Dir.path.join(arena, &.{ root, "trace.log" });

    const items = [_]file_mutation_contract.EvaluatedPermissionTarget{.{
        .kind = .target,
        .disposition = .target_entry,
        .path_end = target_path.len,
        .expected_identity = null,
        .rule = .none,
        .session_grant_allowed = false,
    }};
    var folder_grant_tool = "edit".*;
    var folder_grant_target = "/workspace/**".*;
    const folder_grants = [_]PermissionGrant{.{
        .shell_epoch = 0,
        .tool_name = &folder_grant_tool,
        .target_path = &folder_grant_target,
    }};
    // No exact grants are recorded and no read disclosure is needed, so the
    // only grants available are the folder offer's.
    const file_auth: file_mutation_contract.FileExecutionAuthorization = .{
        .input = input,
        .policy_targets = .{
            .canonical_target_path = target_path,
            .anchor = .{
                .scope = .workspace,
                .path_end = "/workspace".len,
                .identity = .{ .device = 0, .inode = 0, .kind = .directory },
                .relative_components = &.{},
            },
            .traversal_directories = &.{},
            .items = &items,
            .prompt_required = true,
        },
        .grant_offer = .{ .grants = &folder_grants, .scope = .workspace_files },
    };

    debug_trace.resetForTest();
    defer debug_trace.resetForTest();
    try debug_trace.configureForTestWithScopes(std.testing.allocator, trace_path, "permission");

    var grants: std.ArrayList(PermissionGrant) = .empty;
    try appendOnceFileMutationExecutionGrants(arena, &grants, file_auth, 0);
    debug_trace.shutdown();

    try std.testing.expectEqual(@as(usize, 1), grants.items.len);
    try std.testing.expectEqualStrings("edit", grants.items[0].tool_name);
    try std.testing.expectEqualStrings("/workspace/**", grants.items[0].target_path);

    const trace = try tmp.dir.readFileAlloc(io_mod.getIo(), "trace.log", arena, .limited(1 << 16));
    const line = try arena.print(
        "event=file_once_grants_fallback tool_name={s} exact_grants=0 offer_grants=1 reason=no_exact_grants_recorded",
        .{tool_name},
    );
    try std.testing.expectEqual(@as(usize, 1), std.mem.count(u8, trace, line));
    try std.testing.expectEqual(@as(usize, 0), std.mem.count(u8, trace, other_tool_name));
    try std.testing.expectEqual(@as(usize, 0), std.mem.count(u8, trace, target_path));
}

test "a call whose error changes and a command whose output names a schema do not stop the turn" {
    const alloc = std.testing.allocator;
    const Reason = IdenticalFailureEscalationState.StopReason;
    var state: IdenticalFailureEscalationState = .{};
    defer state.deinit(alloc);

    const fetch: ToolCall = .{ .id = "f", .name = "web_fetch", .arguments_json = "{\"url\":\"http://localhost:1\"}" };
    for ([_][]const u8{ "connection refused", "HTTP 503", "HTTP 500" }, 1..) |output, count| {
        state.beginBatch();
        try std.testing.expectEqual(@as(u32, @intCast(count)), try state.observeOutcome(alloc, fetch, true, output));
        try std.testing.expectEqual(Reason.none, state.finishBatch(false));
    }
    for ([_]Reason{ .none, .repeated_identical_failure }) |expected| {
        state.beginBatch();
        _ = try state.observeOutcome(alloc, fetch, true, "HTTP 500");
        try std.testing.expectEqual(expected, state.finishBatch(false));
    }

    for ([_][]const u8{ "{\"command\":\"a\"}", "{\"command\":\"b\"}", "{\"command\":\"c\"}", "{\"command\":\"d\"}" }) |args| {
        state.beginBatch();
        const migrate: ToolCall = .{ .id = "m", .name = "shell", .arguments_json = args };
        _ = try state.observeOutcome(alloc, migrate, true, "exit 1: missing required column in input schema, value must be a number");
        try std.testing.expectEqual(Reason.none, state.finishBatch(false));
    }
}

test "findClosestToolName resolves common hallucinated aliases, typos, and dynamic MCP tools" {
    const registry = test_builtin_tools.advertisement_set.registry;
    const dynamic = [_][]const u8{"mcp_github_list_issues"};

    try std.testing.expectEqualStrings("shell", findClosestToolName("bash", registry, &dynamic).?);
    try std.testing.expectEqualStrings("shell", findClosestToolName("run_command", registry, &dynamic).?);
    try std.testing.expectEqualStrings("read_file", findClosestToolName("readFile", registry, &dynamic).?);
    try std.testing.expectEqualStrings("edit_file", findClosestToolName("edit_flie", registry, &dynamic).?);
    try std.testing.expectEqualStrings("grep_files", findClosestToolName("grep", registry, &dynamic).?);
    try std.testing.expectEqualStrings("glob_files", findClosestToolName("find_files", registry, &dynamic).?);
    try std.testing.expectEqualStrings("mcp_github_list_issues", findClosestToolName("mcp_github_list_issue", registry, &dynamic).?);
    try std.testing.expectEqual(@as(?[]const u8, null), findClosestToolName("totally_unrelated_xyzzy_123", registry, &dynamic));
}

test "enrichUnknownToolOutput appends closest valid tool hint and avoids duplicate hints" {
    const alloc = std.testing.allocator;
    const registry = test_builtin_tools.advertisement_set.registry;
    const enriched = try enrichUnknownToolOutput(alloc, "unknown tool: readFile", "readFile", registry, &.{});
    defer alloc.free(enriched);
    try std.testing.expect(std.mem.find(u8, enriched, "Did you mean `read_file`?") != null);

    // Calling again on already-enriched text does not double-append.
    const second = try enrichUnknownToolOutput(alloc, enriched, "readFile", registry, &.{});
    try std.testing.expectEqualStrings(enriched, second);

    // Unknown tool with no close match still injects schema guidance.
    const fallback = try enrichUnknownToolOutput(alloc, "unknown tool: xyzzy_nope", "xyzzy_nope", registry, &.{});
    defer alloc.free(fallback);
    try std.testing.expect(std.mem.find(u8, fallback, "declared tool schema") != null);
}

test "IdenticalFailureEscalationState trips deterministic loop breaker on 3rd identical failure or 3 consecutive invalid-tool steps" {
    const alloc = std.testing.allocator;
    var state: IdenticalFailureEscalationState = .{};
    defer state.deinit(alloc);

    const bad_edit: ToolCall = .{ .id = "e1", .name = "edit_file", .arguments_json = "{\"path\":\"a.zig\"}" };
    state.beginBatch();
    try std.testing.expectEqual(@as(u32, 1), try state.observeOutcome(alloc, bad_edit, true, "old_string not found"));
    try std.testing.expectEqual(IdenticalFailureEscalationState.StopReason.none, state.finishBatch(false));

    state.beginBatch();
    try std.testing.expectEqual(@as(u32, 2), try state.observeOutcome(alloc, bad_edit, true, "old_string not found"));
    try std.testing.expectEqual(IdenticalFailureEscalationState.StopReason.none, state.finishBatch(false));

    state.beginBatch();
    try std.testing.expectEqual(@as(u32, 3), try state.observeOutcome(alloc, bad_edit, true, "old_string not found"));
    try std.testing.expectEqual(IdenticalFailureEscalationState.StopReason.repeated_identical_failure, state.finishBatch(false));

    // A file edit resets the streak.
    state.beginBatch();
    try std.testing.expectEqual(IdenticalFailureEscalationState.StopReason.none, state.finishBatch(true));

    // Varying arguments on invalid tool/schema errors still stops after 3 consecutive steps.
    for ([_][]const u8{ "{\"a\":1}", "{\"a\":2}", "{\"a\":3}" }, 0..) |args, idx| {
        state.beginBatch();
        const call: ToolCall = .{ .id = "u", .name = "bad_tool", .arguments_json = args };
        _ = try state.observeOutcome(alloc, call, true, "unknown tool: bad_tool");
        const expected: IdenticalFailureEscalationState.StopReason = if (idx == 2) .repeated_invalid_tool_or_schema else .none;
        try std.testing.expectEqual(expected, state.finishBatch(false));
    }
}
