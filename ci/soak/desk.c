/* Stands in for Explorer's desktop in Wine, starts the app on it and disturbs it at random:
 * Explorer restarts, monitor changes, locking, covering windows. Prints one line per event
 * and one per simulated hour with what the app is using. Started by soak.py.
 * desk.exe <app.exe> <seed> <days> <ca.der> */
#include <windows.h>
#include <tlhelp32.h>
#include <wincrypt.h>
#include <winternl.h>
#include <stdint.h>
#include <stdio.h>

#define MINUTE 60000ULL
static HWND icons, layer, progman, cover;
static PROCESS_INFORMATION app;
static uint64_t seed;

static uint32_t roll(uint32_t below) { /* splitmix64: the same everywhere for one seed */
    uint64_t z = (seed += 0x9E3779B97F4A7C15ULL);
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ULL;
    z = (z ^ (z >> 27)) * 0x94D049BB133111EBULL;
    return (uint32_t)((z ^ (z >> 31)) % below);
}
static ULONGLONG begun;
static void say(const char *what) {
    printf("%8.3f h  %s\n", (GetTickCount64() - begun) / 3600000.0, what);
    fflush(stdout);
}

/* The old wallpaper is pure magenta, so that soak.py can see where ours is missing. */
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) {
    if (m == WM_ERASEBKGND) {
        RECT r;
        GetClientRect(w, &r);
        HBRUSH brush = CreateSolidBrush(RGB(255, 0, 255));
        FillRect((HDC)a, &r, brush);
        DeleteObject(brush);
        return 1;
    }
    return DefWindowProcW(w, m, a, b);
}
static HWND make(const wchar_t *name, HWND parent, DWORD show) {
    WNDCLASSW c = { .lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = name };
    RegisterClassW(&c);
    return CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, name, L"Program Manager",
                           (parent ? WS_CHILD : WS_POPUP) | WS_CLIPCHILDREN | show, 0, 0,
                           GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), parent, NULL, c.hInstance, NULL);
}
/* The classic layout described in src/desktop.rs. The last one made is on top. The icon
 * windows stay hidden, or they would cover the sky: Wine has no see-through ones. */
static void make_desktop(void) {
    progman = make(L"Progman", NULL, 0);
    layer = make(L"WorkerW", NULL, WS_VISIBLE);
    icons = make(L"WorkerW", NULL, 0);
    make(L"SHELLDLL_DefView", icons, 0);
}
static void drop_desktop(void) {
    DestroyWindow(icons);
    DestroyWindow(layer);
    DestroyWindow(progman);
}
static void run(ULONGLONG ms) {
    ULONGLONG end = GetTickCount64() + ms, now;
    while ((now = GetTickCount64()) < end) {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        MsgWaitForMultipleObjects(0, NULL, FALSE, (DWORD)(end - now < 5000 ? end - now : 5000), QS_ALLINPUT);
    }
}
static HWND control(void) { return FindWindowW(L"WXDynamicDesktop", NULL); }
static void resize(int w, int h) {
    DEVMODEW d = { .dmSize = sizeof d, .dmFields = DM_PELSWIDTH | DM_PELSHEIGHT, .dmPelsWidth = w, .dmPelsHeight = h };
    char text[80];
    sprintf(text, "monitor %dx%d: %ld", w, h, ChangeDisplaySettingsW(&d, 0));
    say(text);
    SetWindowPos(layer, NULL, 0, 0, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}
static int threads(void) {
    THREADENTRY32 t = { .dwSize = sizeof t };
    HANDLE all = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    int n = 0;
    for (BOOL more = Thread32First(all, &t); more; more = Thread32Next(all, &t)) n += t.th32OwnerProcessID == app.dwProcessId;
    CloseHandle(all);
    return n;
}
/* Wine leaves GetProcessHandleCount at 0, but lists every handle there is. */
static int handles(void) {
    static struct { ULONG_PTR count, unused; struct { void *object; ULONG_PTR pid, handle; ULONG access; USHORT a, b; ULONG c, d; } all[60000]; } list;
    ULONG size;
    int n = 0;
    if (NtQuerySystemInformation(64, &list, sizeof list, &size)) return 0;
    for (ULONG_PTR i = 0; i < list.count; i++) n += list.all[i].pid == app.dwProcessId;
    return n;
}
static int sample(void) {
    DWORD code;
    DWORD_PTR answer;
    char text[200];
    GetExitCodeProcess(app.hProcess, &code);
    if (code != STILL_ACTIVE) {
        sprintf(text, "FAIL the app is gone, exit code %lx", code);
        say(text);
        return 0;
    }
    /* Waits are sped up too: this is a few real seconds. */
    if (!SendMessageTimeoutW(control(), WM_NULL, 0, 0, SMTO_NORMAL, 10 * MINUTE, &answer)) say("FAIL the app does not answer");
    sprintf(text, "use handles=%d threads=%d", handles(), threads());
    say(text);
    return 1;
}
static void trust(const char *file) { /* soak.py's stand-in for the forecast service */
    BYTE der[8192];
    DWORD n = 0;
    HANDLE f = CreateFileA(file, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(f, der, sizeof der, &n, NULL);
    CloseHandle(f);
    HCERTSTORE root = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_CURRENT_USER, L"ROOT");
    if (!CertAddEncodedCertificateToStore(root, X509_ASN_ENCODING, der, n, CERT_STORE_ADD_REPLACE_EXISTING, NULL)) say("no certificate");
    CertCloseStore(root, 0);
}

int main(int argc, char **argv) {
    if (argc < 5) return 2;
    seed = strtoull(argv[2], NULL, 10);
    double days = atof(argv[3]);
    begun = GetTickCount64();
    trust(argv[4]);
    make_desktop();
    run(2000);
    STARTUPINFOA s = { .cb = sizeof s };
    /* Wine's own services can miss their sped-up deadlines while starting on a busy computer,
     * and then making the app's first window can fail. The app gives up on that. */
    for (int tries = 0; tries < 5; tries++) {
        DWORD code;
        if (!CreateProcessA(argv[1], NULL, NULL, NULL, FALSE, 0, NULL, NULL, &s, &app)) return 3;
        run(5 * MINUTE);
        GetExitCodeProcess(app.hProcess, &code);
        if (code == STILL_ACTIVE) break;
        say("the app stopped while starting, once more");
    }
    ULONGLONG end = begun + (ULONGLONG)(days * 1440 * MINUTE), next = 0;
    while (GetTickCount64() < end) {
        if (GetTickCount64() >= next) {
            next = GetTickCount64() + 60 * MINUTE;
            if (!sample()) return 1;
        }
        int what = roll(10);
        if (what < 2) {
            say("Explorer restarts");
            drop_desktop();
            run((1 + roll(20)) * 1000);
            make_desktop();
            if (roll(4)) PostMessageW(HWND_BROADCAST, RegisterWindowMessageW(L"TaskbarCreated"), 0, 0);
        } else if (what < 4) {
            static const int sizes[][2] = { { 320, 240 }, { 400, 300 }, { 240, 320 } };
            for (int n = roll(3); n >= 0; n--) { /* sometimes several at once, as when docking */
                int i = roll(3);
                resize(sizes[i][0], sizes[i][1]);
                run(roll(3000));
            }
        } else if (what < 6) {
            say("locked");
            PostMessageW(control(), WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, 0);
            run((1 + roll(90)) * MINUTE);
            say("unlocked");
            PostMessageW(control(), WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK, 0);
        } else if (what < 8) {
            say("covered");
            cover = make(L"SoakCover", NULL, 0);
            SetWindowLongPtrW(cover, GWL_EXSTYLE, 0);
            SetWindowPos(cover, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            run((1 + roll(60)) * MINUTE);
            DestroyWindow(cover);
            say("uncovered");
        }
        run((5 + roll(40)) * MINUTE);
        say("settled"); /* soak.py takes a picture now */
        run(5 * MINUTE);
    }
    sample();
    PostMessageW(control(), WM_CLOSE, 0, 0);
    if (WaitForSingleObject(app.hProcess, 20 * MINUTE)) say("FAIL the app does not close");
    else say("closed");
    return 0;
}
