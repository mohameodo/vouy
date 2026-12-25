#include <winsock2.h>
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>
#include <stdlib.h>
static SOCKET line;
static CRITICAL_SECTION lock;
static void all(const char *p, int n) { while (n > 0) { int k = send(line, p, n, 0); if (k <= 0) ExitProcess(97); p += k; n -= k; } }
static void frame(char kind, const char *p, unsigned n) { EnterCriticalSection(&lock); all(&kind, 1); all((char *)&n, 4); all(p, n); LeaveCriticalSection(&lock); }
static void word(char kind, const wchar_t *w) { int n = WideCharToMultiByte(CP_UTF8, 0, w, -1, 0, 0, 0, 0); char *s = malloc(n); WideCharToMultiByte(CP_UTF8, 0, w, -1, s, n, 0, 0); frame(kind, s, n - 1); free(s); }
static DWORD WINAPI feed(void *x) { static char b[65536]; DWORD n; HANDLE in = GetStdHandle(STD_INPUT_HANDLE); while (ReadFile(in, b, sizeof b, &n, 0) && n) frame('i', b, n); frame('z', "", 0); return 0; }
static int fill(char *p, int n) { while (n > 0) { int k = recv(line, p, n, 0); if (k <= 0) return 0; p += k; n -= k; } return 1; }
typedef struct { ULONG_PTR status, block, a, b, id, parent; } ABOUT;
LONG NTAPI NtQueryInformationProcess(HANDLE, int, void *, ULONG, ULONG *);
static int port_of(HANDLE p, char *into) {
    ABOUT about; char *at; static wchar_t all[32768]; SIZE_T got = 0; ULONG used;
    if (NtQueryInformationProcess(p, 0, &about, sizeof about, &used)) return 0;
    if (!ReadProcessMemory(p, (char *)about.block + 0x20, &at, 8, &got) || !ReadProcessMemory(p, at + 0x80, &at, 8, &got)) return 0;
    for (int n = sizeof all - 4; n > 4096 && !ReadProcessMemory(p, at, all, n, &got); n -= 4096) got = 0;
    for (wchar_t *e = all; e < all + got / 2 && *e; e += wcslen(e) + 1) if (!wcsncmp(e, L"UNIX_PORT=", 10)) return WideCharToMultiByte(CP_UTF8, 0, e + 10, -1, into, 60, 0, 0);
    return 0;
}
static void port_of_parents(char *into) {
    HANDLE p = GetCurrentProcess(); ABOUT about; ULONG used;
    for (int i = 0; i < 6 && p; i++) { if (NtQueryInformationProcess(p, 0, &about, sizeof about, &used)) return; p = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, about.parent); if (p && port_of(p, into)) return; }
}
int main(void) {
    WSADATA d; WSAStartup(0x202, &d); InitializeCriticalSection(&lock);
    line = WSASocketW(AF_INET, SOCK_STREAM, 0, 0, 0, WSA_FLAG_OVERLAPPED | 0x80);
    struct sockaddr_in a = {0}; a.sin_family = AF_INET; a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    static wchar_t text[32768], own[4096]; char port[64] = "";
    GetModuleFileNameW(0, own, 4096);
    if (!GetEnvironmentVariableA("UNIX_PORT", port, 60)) port_of_parents(port);
    a.sin_port = htons(atoi(port));
    if (connect(line, (void *)&a, sizeof a)) { fprintf(stderr, "no helper at %s\n", port); return 96; }
    word('p', own); GetCurrentDirectoryW(32768, text); word('d', text);
    int c; wchar_t **v = CommandLineToArgvW(GetCommandLineW(), &c); for (int i = 1; i < c; i++) word('a', v[i]);
    for (wchar_t *e = GetEnvironmentStringsW(); *e; e += wcslen(e) + 1) word('e', e);
    DWORD m; HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE), err = GetStdHandle(STD_ERROR_HANDLE);
    if (GetConsoleMode(out, &m)) frame('t', "", 0);
    frame('g', "", 0); CreateThread(0, 0, feed, 0, 0, 0);
    for (;;) { char h[5]; static char b[1 << 20]; if (!fill(h, 5)) return 95; unsigned n; memcpy(&n, h + 1, 4); if (n > sizeof b || !fill(b, n)) return 95; DWORD w;
        if (h[0] == 'x') { int code; memcpy(&code, b, 4); ExitProcess(code); }
        WriteFile(h[0] == 'o' ? out : err, b, n, &w, 0); }
}
