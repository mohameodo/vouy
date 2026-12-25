import re

on = False
PATHS = "the profile names a program with a Unix path, which Windows does not have"
SIGNALS = "the test looks at signals, which Windows does not have"
LINKS = "Wine shows a link made on the Unix side as the file it points to"
DOOR = "the commands run on the Unix side and can not start the Windows engine"
BY_COMMANDS = (
    "a_command_gets_the_data_of_a_tool",
    "a_command_hears_why_a_tool_failed",
    "a_command_finds_tools_and_their_arguments",
    "wrong_words_for_a_call",
    "a_call_needs_the_door_of_its_command",
    "what_the_door_says_to_other_requests",
    "ask_mode_asks_before_a_command_calls_a_tool",
    "a_refused_call_of_a_command_runs_nothing",
    "an_answer_for_the_session_covers_later_calls_of_commands",
    "the_door_is_private_and_goes_with_the_engine",
    "a_call_between_turns_waits_for_the_next_turn",
    "more_calls_than_run_at_once_wait_their_turn",
    "a_child_may_call_tools_from_its_commands",
    "a_call_that_finds_no_turn_gives_up",
    "commands_of_a_run_without_an_app_call_tools_too",
    "a_free_call_between_turns_runs_at_once",
    "a_cancel_refuses_the_open_question_of_a_command",
    "the_command_of_a_child_asks_through_its_parent",
)
UNREACHABLE = {
    "session.private_files": "Windows has no mode bits; the folder of the user has the access list",
    "session.two_engines_one_chat": "the engine names its Windows process, the test knows the Unix one",
    "mcp.servers_of_the_profile": PATHS,
    "mcp.the_mcp_command_shows_a_server": PATHS,
    "mcp.a_polite_stop_ends_servers_and_commands": SIGNALS,
    "mcp.an_interrupt_ends_servers_and_commands": SIGNALS,
    "mcp.a_stop_ends_what_the_ask_command_started": SIGNALS,
    "skills.opening_a_skill": LINKS,
    "skills.linked_skills_need_a_configured_folder": LINKS,
    "skills.a_note_is_told_once_in_a_session": LINKS,
    "tools.write_file_keeps_mode_and_follows_no_surprise": LINKS,
    "tools.a_stopped_command_can_clean_up": SIGNALS,
    "tools.shell_stops_a_running_command": SIGNALS,
    "tools.shell_runs_commands": SIGNALS,
    "tools.a_command_keeps_its_status_and_signal": SIGNALS,
    "tools.shell_reads_the_startup_files": "PowerShell starts without a profile",
    "tools.the_model_is_offered_the_same_tools": "the shell tool speaks of PowerShell on Windows",
    **{f"mcp.{name}": DOOR for name in BY_COMMANDS},
}


def plain(value):
    if not on:
        return value
    if isinstance(value, str):
        if "Z:" not in value:
            return value
        value = re.sub(r"Z:\\tmp\\[^\"\r\n]*", lambda m: m.group(0)[2:].replace("\\", "/"), value)
        return value.replace("Z:/tmp/", "/tmp/")
    if isinstance(value, list):
        return [plain(one) for one in value]
    if isinstance(value, dict):
        return {plain(name): plain(one) for name, one in value.items()}
    return value


def native(text):
    return re.sub(r"(?<![A-Za-z0-9:/._~-])/tmp/", "Z:/tmp/", text) if on else text
