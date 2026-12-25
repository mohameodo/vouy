#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0A00
#define INITGUID
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>
#include <tlhelp32.h>
#include <knownfolders.h>
#include <propsys.h>
#include <propkey.h>
#include <wchar.h>

#define NAME L"Vouy Dream"
#define APP_ID L"MohameOdo.VouyDream"
#define ROOM 32768
#define LOST 127
#define LOOK_EVERY 5000
#define REST_AFTER 30000
#define REST_AGAIN 600000
#define RUNTIME_PAGE L"https://aka.ms/vs/17/release/vc_redist.x64.exe"

static wchar_t own[ROOM], here[ROOM], app[ROOM], engine[ROOM], local[ROOM], data[ROOM], line[ROOM + 8], text[ROOM * 2];
static BOOL silent;

static BOOL join(wchar_t *out, const wchar_t *a, const wchar_t *b) {
    if (wcslen(a) + wcslen(b) >= ROOM) return FALSE;
    wcscpy(out, a);
    wcscat(out, b);
    return TRUE;
}

static BOOL is_file(const wchar_t *path) {
    static wchar_t full[ROOM + 8];
    BOOL plain = path[0] != 0 && path[1] == L':' && wcslen(path) >= 240;
    wcscpy(full, plain ? L"\\\\?\\" : L"");
    wcscat(full, path);
    DWORD kind = GetFileAttributesW(full);
    return kind != INVALID_FILE_ATTRIBUTES && !(kind & FILE_ATTRIBUTE_DIRECTORY);
}

static BOOL is_folder(const wchar_t *path) {
    DWORD kind = GetFileAttributesW(path);
    return kind != INVALID_FILE_ATTRIBUTES && (kind & FILE_ATTRIBUTE_DIRECTORY);
}

static int trouble(const wchar_t *message) {
    if (!silent) MessageBoxW(NULL, message, NAME, MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
    return 1;
}

static int trouble_with(const wchar_t *before, const wchar_t *path, const wchar_t *after) {
    wcscpy(text, before);
    wcsncat(text, path, 1000);
    wcscat(text, after);
    return trouble(text);
}

static BOOL find_places(void) {
    DWORD size = GetModuleFileNameW(NULL, own, ROOM);
    if (size == 0 || size >= ROOM) return FALSE;
    if (wcsncmp(own, L"\\\\?\\", 4) == 0 && own[4] != 0 && own[5] == L':') memmove(own, own + 4, (wcslen(own + 4) + 1) * sizeof(wchar_t));
    wcscpy(here, own);
    wchar_t *end = wcsrchr(here, L'\\');
    if (!end) return FALSE;
    end[0] = 0;
    return join(app, here, L"\\bin\\vouy-app.exe") && join(engine, here, L"\\bin\\vouy-dream.exe");
}

static BOOL find_data(void) {
    PWSTR found = NULL;
    BOOL good = SUCCEEDED(SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DONT_VERIFY, NULL, &found)) && join(local, found, L"") && join(data, local, L"\\.vouy");
    CoTaskMemFree(found);
    return good;
}

static BOOL has_library(const wchar_t *name) {
    static wchar_t path[ROOM];
    UINT size = GetSystemDirectoryW(path, ROOM - 64);
    if (size > 0 && size < ROOM - 64 && join(path + size, L"\\", name) && is_file(path)) return TRUE;
    return wcslen(here) < ROOM - 64 && join(path, here, L"\\bin\\") && join(path + wcslen(path), L"", name) && is_file(path);
}

static BOOL old_windows(void) {
    typedef LONG(WINAPI * Ask)(OSVERSIONINFOW *);
    HMODULE library = GetModuleHandleW(L"ntdll.dll");
    Ask ask = library ? (Ask)(void *)GetProcAddress(library, "RtlGetVersion") : NULL;
    OSVERSIONINFOW version = {.dwOSVersionInfoSize = sizeof version};
    if (!ask || ask(&version) != 0) return FALSE;
    return version.dwMajorVersion < 10 || (version.dwMajorVersion == 10 && version.dwBuildNumber < 15063);
}

static int check(void) {
    if (!is_file(app)) return trouble_with(L"Vouy Dream is not complete. This file is missing:\n\n", app, L"\n\nInstall Vouy Dream again. If you use the zip file, unpack all of it first.");
    if (!is_file(engine)) return trouble_with(L"Vouy Dream is not complete. This file is missing:\n\n", engine, L"\n\nInstall Vouy Dream again. If you use the zip file, unpack all of it first.");
    if (old_windows()) return trouble(L"Vouy Dream needs Windows 10 version 1703 or newer.");
    if (!has_library(L"vcruntime140.dll")) {
        if (silent) return 1;
        const wchar_t *question = L"Vouy Dream needs the Microsoft Visual C++ Redistributable for x64. It is not on this computer.\n\nDownload it from Microsoft now? Install it, then start Vouy Dream again.";
        if (MessageBoxW(NULL, question, NAME, MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND) == IDYES) ShellExecuteW(NULL, L"open", RUNTIME_PAGE, NULL, NULL, SW_SHOWNORMAL);
        return 1;
    }
    return 0;
}

static void prepare(BOOL for_app) {
    SetEnvironmentVariableW(L"VOUY_BIN", own);
    SetEnvironmentVariableW(L"VOUY_ENGINE", engine);
    SetEnvironmentVariableW(L"VOUY_APP", app);
    SetEnvironmentVariableW(L"VOUY_AUTO_UPGRADE", L"0");
    SetEnvironmentVariableW(L"VOUY_DISABLE_KEYCHAIN", L"1");
    SetEnvironmentVariableW(L"VOUY_SITE", L"http://127.0.0.1:9");
    SetEnvironmentVariableW(L"VOUY_HOME", NULL);
    SetEnvironmentVariableW(L"HOME", for_app ? NULL : local);
    static wchar_t git[ROOM];
    DWORD size = GetEnvironmentVariableW(L"USERPROFILE", git, ROOM - 16);
    if (size == 0 || size >= ROOM - 16 || GetEnvironmentVariableW(L"GIT_CONFIG_GLOBAL", NULL, 0) != 0) return;
    wcscat(git, L"\\.gitconfig");
    if (is_file(git)) SetEnvironmentVariableW(L"GIT_CONFIG_GLOBAL", git);
}

static BOOL launch(const wchar_t *program, const wchar_t *tail, DWORD flags, BOOL inherit, const wchar_t *folder, STARTUPINFOW *start, PROCESS_INFORMATION *made) {
    static wchar_t image[ROOM + 8];
    if (wcslen(program) + wcslen(tail) + 4 >= ROOM) {
        SetLastError(ERROR_FILENAME_EXCED_RANGE);
        return FALSE;
    }
    wcscpy(line, L"\"");
    wcscat(line, program);
    wcscat(line, L"\"");
    if (tail[0]) {
        wcscat(line, L" ");
        wcscat(line, tail);
    }
    wcscpy(image, wcslen(program) >= 240 && program[1] == L':' ? L"\\\\?\\" : L"");
    wcscat(image, program);
    return CreateProcessW(image, line, NULL, NULL, inherit, flags, NULL, folder, start, made);
}

static BOOL has_own_shortcut(void) {
    static wchar_t path[ROOM];
    PWSTR programs = NULL;
    BOOL found = SUCCEEDED(SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DONT_VERIFY, NULL, &programs)) && join(path, programs, L"\\" NAME L".lnk") && is_file(path);
    CoTaskMemFree(programs);
    return found;
}

static int open_app(void) {
    int missing = check();
    if (missing) return missing;
    if (!is_folder(data) && !CreateDirectoryW(data, NULL)) return trouble_with(L"The folder for the data of Vouy Dream could not be made:\n\n", data, L"");
    prepare(TRUE);
    static wchar_t folder[ROOM];
    join(folder, here, L"\\bin");
    STARTUPINFOW start = {.cb = sizeof start};
    start.lpTitle = APP_ID;
    start.dwFlags = STARTF_TITLEISAPPID | (has_own_shortcut() ? 0 : STARTF_PREVENTPINNING);
    PROCESS_INFORMATION made = {0};
    if (!launch(app, L"--gui", 0, FALSE, wcslen(folder) < 240 ? folder : local, &start, &made)) {
        static wchar_t reason[1024];
        if (wcslen(app) >= MAX_PATH) return trouble(L"The folder of Vouy Dream has a very long path, and Windows did not start the app there. Move Vouy Dream to a folder with a shorter path.");
        if (!FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, NULL, GetLastError(), 0, reason, 1024, NULL)) reason[0] = 0;
        return trouble_with(L"Windows did not start Vouy Dream.\n\n", reason, L"");
    }
    AllowSetForegroundWindow(made.dwProcessId);
    DWORD code = 0;
    BOOL ended = WaitForSingleObject(made.hProcess, 2500) == WAIT_OBJECT_0 && GetExitCodeProcess(made.hProcess, &code) && code != 0;
    CloseHandle(made.hThread);
    CloseHandle(made.hProcess);
    if (!ended) return 0;
    wsprintfW(text, L"Vouy Dream closed right after the start.\n\nCode: 0x%08lX", code);
    return trouble(text);
}

static BOOL is_id(const wchar_t *id, size_t size) {
    if (size == 0 || size > 128) return FALSE;
    for (size_t at = 0; at < size; at++) {
        wchar_t c = id[at];
        if (!((c >= L'a' && c <= L'z') || (c >= L'A' && c <= L'Z') || (c >= L'0' && c <= L'9') || c == L'-' || c == L'_')) return FALSE;
    }
    return TRUE;
}

static BOOL app_is_alive(const wchar_t *state) {
    WIN32_FILE_ATTRIBUTE_DATA facts;
    if (!GetFileAttributesExW(state, GetFileExInfoStandard, &facts)) return FALSE;
    FILETIME now;
    GetSystemTimeAsFileTime(&now);
    ULARGE_INTEGER a = {.LowPart = now.dwLowDateTime, .HighPart = now.dwHighDateTime};
    ULARGE_INTEGER b = {.LowPart = facts.ftLastWriteTime.dwLowDateTime, .HighPart = facts.ftLastWriteTime.dwHighDateTime};
    return a.QuadPart < b.QuadPart || a.QuadPart - b.QuadPart < 500000000ULL;
}

static int open_link(const wchar_t *link) {
    static wchar_t click[ROOM], state[ROOM];
    const wchar_t *id = wcsstr(link, L"://") + 3;
    if (_wcsnicmp(id, L"task/", 5) != 0) return open_app();
    id += 5;
    size_t size = wcslen(id);
    while (size > 0 && id[size - 1] == L'/') size--;
    if (!is_id(id, size) || !join(click, data, L"\\open-task") || !join(state, data, L"\\window-state")) return open_app();
    CreateDirectoryW(data, NULL);
    char plain[128];
    for (size_t at = 0; at < size; at++) plain[at] = (char)id[at];
    HANDLE file = CreateFileW(click, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (file == INVALID_HANDLE_VALUE) return open_app();
    DWORD wrote = 0;
    WriteFile(file, plain, (DWORD)size, &wrote, NULL);
    CloseHandle(file);
    if (app_is_alive(state)) {
        AllowSetForegroundWindow(ASFW_ANY);
        for (int tries = 0; tries < 30; tries++) {
            if (!is_file(click)) return 0;
            Sleep(100);
        }
    }
    return open_app();
}

static BOOL is_for_app(int count, wchar_t **words) {
    static const wchar_t *const known[] = {L"--gui", L"telegram", L"telegram-send", L"copilot-token", L"kimi-token", L"provider-key", L"import", L"memory", L"remote-serve"};
    for (size_t at = 0; at < sizeof known / sizeof *known; at++) if (wcscmp(words[1], known[at]) == 0) return TRUE;
    const wchar_t *detail = count > 2 ? words[2] : L"";
    if (wcscmp(words[1], L"tides") == 0) return wcscmp(detail, L"serve") == 0 || wcscmp(detail, L"run") == 0;
    return wcscmp(words[1], L"login") == 0 && wcscmp(detail, L"openrouter") == 0;
}

static HANDLE stream(DWORD which) {
    HANDLE handle = GetStdHandle(which);
    if (handle && handle != INVALID_HANDLE_VALUE && SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)) return handle;
    SECURITY_ATTRIBUTES shared = {sizeof shared, NULL, TRUE};
    return CreateFileW(L"NUL", which == STD_INPUT_HANDLE ? GENERIC_READ : GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &shared, OPEN_EXISTING, 0, NULL);
}

static HANDLE job;

static void end_children_with_us(void) {
    job = CreateJobObjectW(NULL, NULL);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits = {0};
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
    if (!job || !SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits, sizeof limits)) return;
    AssignProcessToJobObject(job, GetCurrentProcess());
}

static void let_children_finish(void) {
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits = {0};
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
    if (job) SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits, sizeof limits);
}

static const wchar_t *after_name(const wchar_t *all) {
    if (*all == L'"') {
        for (all++; *all && *all != L'"'; all++) {}
        if (*all) all++;
    } else {
        while (*all && *all != L' ' && *all != L'\t') all++;
    }
    while (*all == L' ' || *all == L'\t') all++;
    return all;
}

static HANDLE app_above(DWORD *id) {
    HANDLE list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (list == INVALID_HANDLE_VALUE) return NULL;
    PROCESSENTRY32W entry = {.dwSize = sizeof entry};
    DWORD above = 0, self = GetCurrentProcessId();
    for (BOOL more = Process32FirstW(list, &entry); more && !above; more = Process32NextW(list, &entry))
        if (entry.th32ProcessID == self) above = entry.th32ParentProcessID;
    CloseHandle(list);
    HANDLE process = above ? OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, above) : NULL;
    if (!process) return NULL;
    static wchar_t path[ROOM];
    DWORD size = ROOM;
    if (QueryFullProcessImageNameW(process, 0, path, &size) && _wcsicmp(path, app) == 0) {
        *id = above;
        return process;
    }
    CloseHandle(process);
    return NULL;
}

static void let_go(HANDLE process) {
    if (process) SetProcessWorkingSetSize(process, (SIZE_T)-1, (SIZE_T)-1);
}

static void wait_and_rest(HANDLE child) {
    DWORD id = 0;
    HANDLE shown = app_above(&id);
    if (!shown) {
        WaitForSingleObject(child, INFINITE);
        return;
    }
    ULONGLONG since = GetTickCount64(), wait = REST_AFTER;
    while (WaitForSingleObject(child, LOOK_EVERY) == WAIT_TIMEOUT) {
        DWORD front = 0;
        HWND window = GetForegroundWindow();
        if (window) GetWindowThreadProcessId(window, &front);
        if (front == id) {
            since = GetTickCount64();
            wait = REST_AFTER;
        } else if (GetTickCount64() - since >= wait) {
            let_go(shown);
            let_go(child);
            let_go(GetCurrentProcess());
            since = GetTickCount64();
            wait = REST_AGAIN;
        }
    }
    CloseHandle(shown);
}

static int stand_in(BOOL for_app, const wchar_t *tail) {
    prepare(for_app);
    end_children_with_us();
    STARTUPINFOW start = {.cb = sizeof start, .dwFlags = STARTF_USESTDHANDLES};
    start.hStdInput = stream(STD_INPUT_HANDLE);
    start.hStdOutput = stream(STD_OUTPUT_HANDLE);
    start.hStdError = stream(STD_ERROR_HANDLE);
    PROCESS_INFORMATION made = {0};
    if (!launch(for_app ? app : engine, tail, CREATE_NO_WINDOW, TRUE, NULL, &start, &made)) {
        char message[96];
        DWORD wrote = 0;
        int size = wsprintfA(message, "Vouy Dream: the program did not start (error %lu)\r\n", GetLastError());
        WriteFile(start.hStdError, message, (DWORD)size, &wrote, NULL);
        return LOST;
    }
    CloseHandle(start.hStdInput);
    CloseHandle(start.hStdOutput);
    if (start.hStdError != start.hStdOutput) CloseHandle(start.hStdError);
    CloseHandle(made.hThread);
    DWORD code = LOST;
    wait_and_rest(made.hProcess);
    if (WaitForSingleObject(made.hProcess, INFINITE) != WAIT_OBJECT_0 || !GetExitCodeProcess(made.hProcess, &code)) return LOST;
    let_children_finish();
    return (int)code;
}

static int make_shortcut(const wchar_t *path) {
    IShellLinkW *link = NULL;
    IPropertyStore *store = NULL;
    IPersistFile *file = NULL;
    PROPVARIANT id = {.vt = VT_LPWSTR};
    static wchar_t name[] = APP_ID;
    id.pwszVal = name;
    if (FAILED(CoInitializeEx(NULL, COINIT_APARTMENTTHREADED))) return 1;
    BOOL good = SUCCEEDED(CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER, &IID_IShellLinkW, (void **)&link))
        && SUCCEEDED(link->lpVtbl->SetPath(link, own))
        && SUCCEEDED(link->lpVtbl->SetWorkingDirectory(link, here))
        && SUCCEEDED(link->lpVtbl->SetIconLocation(link, own, 0))
        && SUCCEEDED(link->lpVtbl->QueryInterface(link, &IID_IPropertyStore, (void **)&store))
        && SUCCEEDED(store->lpVtbl->SetValue(store, &PKEY_AppUserModel_ID, &id))
        && SUCCEEDED(store->lpVtbl->Commit(store))
        && SUCCEEDED(link->lpVtbl->QueryInterface(link, &IID_IPersistFile, (void **)&file))
        && SUCCEEDED(file->lpVtbl->Save(file, path, TRUE));
    if (file) file->lpVtbl->Release(file);
    if (store) store->lpVtbl->Release(store);
    if (link) link->lpVtbl->Release(link);
    CoUninitialize();
    return good ? 0 : 1;
}

static int run(void) {
    SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    SetDllDirectoryW(L"");
    if (!find_places()) return trouble(L"Windows did not say where Vouy Dream is.");
    if (!find_data()) return trouble(L"Windows did not say where the data of this user is.");
    int count = 0;
    wchar_t **words = CommandLineToArgvW(GetCommandLineW(), &count);
    if (!words || count < 2) return open_app();
    if (_wcsnicmp(words[1], L"vdrm://", 7) == 0 || _wcsnicmp(words[1], L"vouy://", 7) == 0) return open_link(words[1]);
    if (count == 2 && wcscmp(words[1], L"--gui") == 0) return open_app();
    if (count == 2 && wcscmp(words[1], L"--check") == 0) {
        silent = TRUE;
        return check();
    }
    if (count == 3 && wcscmp(words[1], L"--shortcut") == 0) return make_shortcut(words[2]);
    return stand_in(is_for_app(count, words), after_name(GetCommandLineW()));
}

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE before, PWSTR words, int show) {
    (void)instance, (void)before, (void)words, (void)show;
    ExitProcess((UINT)run());
}
