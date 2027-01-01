/* clip-report.asi: press a key in game, get a clipping report for Claude (VISE native plugin, C).
 *
 * On the hotkey (default Scroll Lock, see clip-report.ini) it:
 *   1. takes a screenshot of the game window (DXGI desktop duplication, GDI as fallback),
 *   2. asks vi_body (CBBE) what the player wears and how the body is set, through
 *      mods\body_studio\clip_report_request.json -> clip_report_state.json (same nonce),
 *   3. asks the game where the player is (natives, on VISE's tick),
 *   4. writes <out_dir>\<date_time_nnn>\{shot.jpg, report.json, body.json} and a line in
 *      <out_dir>\reports.log. report.json holds everything: character, place, clothes by name and
 *      id (names from clip-report-names.txt), and vi_body's whole answer,
 *   5. reads the files back, and says on screen what was saved, or in red what is missing.
 * It also writes <out_dir>\heartbeat.txt every 60 s while the game runs, so a reader can tell
 * whether the game is still open. The event "clip_report.take" (any payload) does the same as
 * the key, for scripts such as the Mod Wheel.
 *
 * It also keeps the spoken lines other mods play (it follows vise.log, where they say so) and puts
 * the last ones, with subtitle and mod, in every report: "voice_lines", newest first.
 *
 * No game hooks, no memory writes; natives that only read. Capture and file work run on its own thread.
 */
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#define CINTERFACE
#include <windows.h>
#include <objbase.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <wincodec.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <ctype.h>
#include "vise.h"

#define CR_VERSION "0.4.0"

/* ---------- settings ---------- */
static UINT g_vk = VK_SCROLL;
static char g_key_name[32] = "ScrollLock";
static wchar_t g_out_dir[MAX_PATH]; /* clip-report.ini out_dir, else <VISE folder>\clip-reports */
static wchar_t g_root[MAX_PATH]; /* the VISE folder: the one above plugins */
static int g_max_width = 2560;
static int g_quality = 90;
static int g_wait_body_ms = 5000;
static wchar_t g_body_dir[MAX_PATH]; /* <game dir>\mods\body_studio */
static wchar_t g_ini_path[MAX_PATH];
static wchar_t g_names_path[MAX_PATH]; /* clip-report-names.txt beside the plugin */
static wchar_t g_lines_path[MAX_PATH]; /* clip-report-lines.txt beside the plugin: CONTEXT:take <tab> subtitle */
static wchar_t g_log_path[MAX_PATH]; /* <game dir>\vise.log */

/* ---------- state ---------- */
static const vise_host_api_v1 *g_host;
static vise_handle_t g_key_h, g_hud_h, g_sub_take, g_tick_h;
static HANDLE g_thread, g_wake, g_quit;
static HANDLE g_poll_thread;
static volatile LONG g_pending, g_busy;
static volatile LONG g_count;
static DWORD g_last_take;
static CRITICAL_SECTION g_toast_cs, g_take_cs, g_voice_cs;
static char g_toast[256];
static DWORD g_toast_until;
static int g_toast_bad; /* something is missing: shown in red */
static char g_last_dir[MAX_PATH * 3]; /* for tests */
static char g_last_method[16];
static int g_test_mode; /* tests: no foreground check */

static void logf_(vise_log_level_t lvl, const char *fmt, ...)
{
    char buf[768];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (n < 0) return;
    if (n >= (int)sizeof buf) n = (int)sizeof buf - 1;
    if (g_host && g_host->log) {
        vise_str_view_t v = { buf, (size_t)n };
        g_host->log(g_host->ctx, lvl, v);
    }
}

static void set_toast(DWORD ms, int bad, const char *fmt, ...)
{
    char buf[256];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    EnterCriticalSection(&g_toast_cs);
    strcpy(g_toast, buf);
    g_toast_bad = bad;
    g_toast_until = GetTickCount() + ms;
    LeaveCriticalSection(&g_toast_cs);
}

/* ---------- key names ---------- */
typedef struct { const char *name; UINT vk; } key_name;
static const key_name KEYS[] = {
    {"ScrollLock", VK_SCROLL}, {"Scroll", VK_SCROLL}, {"Pause", VK_PAUSE}, {"PrintScreen", VK_SNAPSHOT},
    {"Insert", VK_INSERT}, {"Delete", VK_DELETE}, {"Home", VK_HOME}, {"End", VK_END},
    {"PageUp", VK_PRIOR}, {"PageDown", VK_NEXT}, {"NumpadMinus", VK_SUBTRACT}, {"NumpadPlus", VK_ADD},
    {"NumpadStar", VK_MULTIPLY}, {"NumpadSlash", VK_DIVIDE}, {"Numpad0", VK_NUMPAD0}, {"Numpad5", VK_NUMPAD5},
};

static UINT parse_key(const char *s)
{
    size_t i;
    for (i = 0; i < sizeof KEYS / sizeof KEYS[0]; i++)
        if (!_stricmp(s, KEYS[i].name)) return KEYS[i].vk;
    if ((s[0] == 'F' || s[0] == 'f') && s[1]) {
        int n = atoi(s + 1);
        if (n >= 1 && n <= 24) return VK_F1 + (UINT)(n - 1);
    }
    if (s[0] && !s[1]) {
        char c = s[0];
        if (c >= 'a' && c <= 'z') c = (char)(c - 32);
        if ((c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')) return (UINT)c;
    }
    if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) {
        unsigned long v = strtoul(s, NULL, 16);
        if (v > 0 && v < 0xFF) return (UINT)v;
    }
    return 0;
}

static void trim(char *s)
{
    char *p = s, *e;
    while (*p == ' ' || *p == '\t') p++;
    memmove(s, p, strlen(p) + 1);
    e = s + strlen(s);
    while (e > s && (e[-1] == ' ' || e[-1] == '\t' || e[-1] == '\r' || e[-1] == '\n')) *--e = 0;
}

static void load_ini(void)
{
    FILE *f = _wfopen(g_ini_path, L"rb");
    char line[600];
    if (!f) {
        logf_(VISE_LOG_INFO, "clip-report: no clip-report.ini, using defaults");
        return;
    }
    while (fgets(line, sizeof line, f)) {
        char *eq, *k, *v;
        if (line[0] == ';' || line[0] == '#' || line[0] == '[') continue;
        eq = strchr(line, '=');
        if (!eq) continue;
        *eq = 0; k = line; v = eq + 1;
        trim(k); trim(v);
        if (!_stricmp(k, "key")) {
            UINT vk = parse_key(v);
            if (vk) { g_vk = vk; snprintf(g_key_name, sizeof g_key_name, "%s", v); }
            else logf_(VISE_LOG_WARN, "clip-report: key=%s not understood, keeping %s", v, g_key_name);
        } else if (!_stricmp(k, "out_dir") && v[0]) {
            MultiByteToWideChar(CP_UTF8, 0, v, -1, g_out_dir, MAX_PATH);
        } else if (!_stricmp(k, "max_width")) {
            int n = atoi(v);
            if (n == 0 || (n >= 640 && n <= 8192)) g_max_width = n;
        } else if (!_stricmp(k, "jpeg_quality")) {
            int n = atoi(v);
            if (n >= 40 && n <= 100) g_quality = n;
        } else if (!_stricmp(k, "wait_body_ms")) {
            int n = atoi(v);
            if (n >= 0 && n <= 10000) g_wait_body_ms = n;
        }
    }
    fclose(f);
}

static void find_paths(void)
{
    wchar_t exe[MAX_PATH], *slash;
    HMODULE self = NULL;
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    slash = wcsrchr(exe, L'\\');
    if (slash) *slash = 0;
    slash = wcsrchr(exe, L'\\');
    if (slash && !_wcsicmp(slash + 1, L"bin")) *slash = 0;
    _snwprintf(g_body_dir, MAX_PATH, L"%ls\\mods\\body_studio", exe);
    g_body_dir[MAX_PATH - 1] = 0;
    _snwprintf(g_log_path, MAX_PATH, L"%ls\\vise.log", exe);
    g_log_path[MAX_PATH - 1] = 0;
    {
        wchar_t env[MAX_PATH];
        DWORD n = GetEnvironmentVariableW(L"VI_BODY_STUDIO_DIR", env, MAX_PATH);
        if (n > 0 && n < MAX_PATH) wcscpy(g_body_dir, env);
    }
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       (LPCWSTR)(void *)find_paths, &self);
    GetModuleFileNameW(self, g_ini_path, MAX_PATH);
    slash = wcsrchr(g_ini_path, L'\\');
    if (slash) wcscpy(slash + 1, L"clip-report.ini");
    wcscpy(g_names_path, g_ini_path);
    wcscpy(g_root, g_ini_path);
    slash = wcsrchr(g_root, L'\\');
    if (slash) *slash = 0;
    slash = wcsrchr(g_root, L'\\');
    if (slash && !_wcsicmp(slash + 1, L"plugins")) *slash = 0;
    _snwprintf(g_out_dir, MAX_PATH, L"%ls\\clip-reports", g_root);
    g_out_dir[MAX_PATH - 1] = 0;
    slash = wcsrchr(g_names_path, L'\\');
    if (slash && slash + 1 - g_names_path + 24 < MAX_PATH) wcscpy(slash + 1, L"clip-report-names.txt");
    wcscpy(g_lines_path, g_names_path);
    slash = wcsrchr(g_lines_path, L'\\');
    if (slash && slash + 1 - g_lines_path + 24 < MAX_PATH) wcscpy(slash + 1, L"clip-report-lines.txt");
}

/* ---------- the game window ---------- */
static HWND g_game_wnd;
static BOOL CALLBACK find_wnd(HWND h, LPARAM lp)
{
    DWORD pid = 0;
    RECT r;
    (void)lp;
    GetWindowThreadProcessId(h, &pid);
    if (pid != GetCurrentProcessId() || !IsWindowVisible(h) || GetWindow(h, GW_OWNER)) return TRUE;
    GetClientRect(h, &r);
    if (r.right - r.left < 320 || r.bottom - r.top < 200) return TRUE;
    g_game_wnd = h;
    return FALSE;
}

static HWND game_window(void)
{
    HWND fg = GetForegroundWindow();
    DWORD pid = 0;
    if (fg) GetWindowThreadProcessId(fg, &pid);
    if (fg && pid == GetCurrentProcessId()) return fg;
    g_game_wnd = NULL;
    EnumWindows(find_wnd, 0);
    return g_game_wnd;
}

static int game_in_front(void)
{
    HWND fg = GetForegroundWindow();
    DWORD pid = 0;
    if (g_test_mode == 1) return 1;
    if (!fg) return 0;
    GetWindowThreadProcessId(fg, &pid);
    return pid == GetCurrentProcessId();
}

static int is_ours(HWND h)
{
    DWORD pid = 0;
    if (h) GetWindowThreadProcessId(h, &pid);
    return h && pid == GetCurrentProcessId();
}

/* The player can see the game: it is in front, or it is not covered and only the keyboard focus is elsewhere. */
static int game_in_view(void)
{
    static const int at[5][2] = { { 2, 2 }, { 1, 1 }, { 3, 1 }, { 1, 3 }, { 3, 3 } }; /* quarters of the window */
    HWND w;
    RECT r;
    int i;
    if (game_in_front()) return 1;
    w = game_window();
    if (!w || IsIconic(w) || !GetClientRect(w, &r)) return 0;
    for (i = 0; i < 5; i++) {
        POINT p;
        p.x = r.right * at[i][0] / 4;
        p.y = r.bottom * at[i][1] / 4;
        ClientToScreen(w, &p);
        if (!is_ours(WindowFromPoint(p))) return 0;
    }
    return 1;
}

/* ---------- pixels ---------- */
typedef struct { BYTE *px; int w, h; } image; /* BGRA, top-down, stride w*4 */

static int looks_black(const image *im)
{
    unsigned long long sum = 0;
    int n = 0, x, y;
    for (y = 0; y < im->h; y += im->h / 32 + 1)
        for (x = 0; x < im->w; x += im->w / 32 + 1) {
            const BYTE *p = im->px + ((size_t)y * im->w + x) * 4;
            sum += p[0] + p[1] + p[2];
            n++;
        }
    return n == 0 || sum / (unsigned long long)n < 6;
}

/* Area-average downscale to max_w (keeps aspect). */
static int downscale(image *im, int max_w)
{
    int nw, nh, x, y;
    BYTE *out;
    if (max_w <= 0 || im->w <= max_w) return 1;
    nw = max_w;
    nh = (int)((long long)im->h * nw / im->w);
    if (nh < 1) nh = 1;
    out = (BYTE *)malloc((size_t)nw * nh * 4);
    if (!out) return 0;
    for (y = 0; y < nh; y++) {
        int y0 = (int)((long long)y * im->h / nh), y1 = (int)((long long)(y + 1) * im->h / nh);
        if (y1 <= y0) y1 = y0 + 1;
        for (x = 0; x < nw; x++) {
            int x0 = (int)((long long)x * im->w / nw), x1 = (int)((long long)(x + 1) * im->w / nw);
            unsigned s0 = 0, s1 = 0, s2 = 0, c = 0;
            int yy, xx;
            if (x1 <= x0) x1 = x0 + 1;
            for (yy = y0; yy < y1; yy++)
                for (xx = x0; xx < x1; xx++) {
                    const BYTE *p = im->px + ((size_t)yy * im->w + xx) * 4;
                    s0 += p[0]; s1 += p[1]; s2 += p[2]; c++;
                }
            {
                BYTE *q = out + ((size_t)y * nw + x) * 4;
                q[0] = (BYTE)(s0 / c); q[1] = (BYTE)(s1 / c); q[2] = (BYTE)(s2 / c); q[3] = 255;
            }
        }
    }
    free(im->px);
    im->px = out; im->w = nw; im->h = nh;
    return 1;
}

/* ---------- capture: DXGI desktop duplication ---------- */
static int capture_dxgi(RECT want, image *out, char *why, size_t why_n)
{
    IDXGIFactory1 *fac = NULL;
    IDXGIAdapter1 *ad = NULL;
    IDXGIOutput *op = NULL;
    IDXGIOutput1 *op1 = NULL;
    ID3D11Device *dev = NULL;
    ID3D11DeviceContext *ctx = NULL;
    IDXGIOutputDuplication *dup = NULL;
    IDXGIResource *res = NULL;
    ID3D11Texture2D *tex = NULL, *stage = NULL;
    DXGI_OUTPUT_DESC od;
    HRESULT hr;
    int ok = 0, found = 0, tries;
    UINT ai, oi;
    POINT c = { (want.left + want.right) / 2, (want.top + want.bottom) / 2 };

    hr = CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&fac);
    if (FAILED(hr)) { snprintf(why, why_n, "CreateDXGIFactory1 %08lx", (unsigned long)hr); return 0; }
    for (ai = 0; !found && IDXGIFactory1_EnumAdapters1(fac, ai, &ad) == S_OK; ai++) {
        for (oi = 0; !found && IDXGIAdapter1_EnumOutputs(ad, oi, &op) == S_OK; oi++) {
            if (SUCCEEDED(IDXGIOutput_GetDesc(op, &od)) && od.AttachedToDesktop && PtInRect(&od.DesktopCoordinates, c)) {
                found = 1;
                break;
            }
            IDXGIOutput_Release(op); op = NULL;
        }
        if (!found) { IDXGIAdapter1_Release(ad); ad = NULL; }
    }
    if (!found) { snprintf(why, why_n, "no monitor holds the window"); goto done; }
    if (od.Rotation != DXGI_MODE_ROTATION_IDENTITY && od.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED) {
        snprintf(why, why_n, "rotated monitor"); goto done;
    }
    hr = D3D11CreateDevice((IDXGIAdapter *)ad, D3D_DRIVER_TYPE_UNKNOWN, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &dev, NULL, &ctx);
    if (FAILED(hr)) { snprintf(why, why_n, "D3D11CreateDevice %08lx", (unsigned long)hr); goto done; }
    hr = IDXGIOutput_QueryInterface(op, &IID_IDXGIOutput1, (void **)&op1);
    if (FAILED(hr)) { snprintf(why, why_n, "no IDXGIOutput1"); goto done; }
    hr = IDXGIOutput1_DuplicateOutput(op1, (IUnknown *)dev, &dup);
    if (FAILED(hr)) { snprintf(why, why_n, "DuplicateOutput %08lx", (unsigned long)hr); goto done; }
    for (tries = 0; tries < 4; tries++) {
        DXGI_OUTDUPL_FRAME_INFO fi;
        hr = IDXGIOutputDuplication_AcquireNextFrame(dup, tries == 0 ? 500 : 150, &fi, &res);
        if (hr == DXGI_ERROR_WAIT_TIMEOUT) continue;
        if (FAILED(hr)) { snprintf(why, why_n, "AcquireNextFrame %08lx", (unsigned long)hr); goto done; }
        if (fi.LastPresentTime.QuadPart != 0 || tries >= 2) break;
        IDXGIResource_Release(res); res = NULL;
        IDXGIOutputDuplication_ReleaseFrame(dup);
    }
    if (!res) { snprintf(why, why_n, "no frame"); goto done; }
    hr = IDXGIResource_QueryInterface(res, &IID_ID3D11Texture2D, (void **)&tex);
    if (FAILED(hr)) { snprintf(why, why_n, "frame is no texture"); goto release_frame; }
    {
        D3D11_TEXTURE2D_DESC d;
        D3D11_MAPPED_SUBRESOURCE m;
        RECT o = od.DesktopCoordinates, r;
        int x, y, w, h;
        ID3D11Texture2D_GetDesc(tex, &d);
        if (d.Format != DXGI_FORMAT_B8G8R8A8_UNORM && d.Format != DXGI_FORMAT_B8G8R8A8_UNORM_SRGB) {
            snprintf(why, why_n, "frame format %u", (unsigned)d.Format); goto release_frame;
        }
        d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; d.MiscFlags = 0;
        d.MipLevels = 1; d.ArraySize = 1; d.SampleDesc.Count = 1; d.SampleDesc.Quality = 0;
        hr = ID3D11Device_CreateTexture2D(dev, &d, NULL, &stage);
        if (FAILED(hr)) { snprintf(why, why_n, "staging %08lx", (unsigned long)hr); goto release_frame; }
        ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)stage, (ID3D11Resource *)tex);
        hr = ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)stage, 0, D3D11_MAP_READ, 0, &m);
        if (FAILED(hr)) { snprintf(why, why_n, "Map %08lx", (unsigned long)hr); goto release_frame; }
        IntersectRect(&r, &want, &o);
        x = r.left - o.left; y = r.top - o.top; w = r.right - r.left; h = r.bottom - r.top;
        if (w > (int)d.Width - x) w = (int)d.Width - x;
        if (h > (int)d.Height - y) h = (int)d.Height - y;
        if (w > 0 && h > 0 && (out->px = (BYTE *)malloc((size_t)w * h * 4)) != NULL) {
            int row;
            for (row = 0; row < h; row++)
                memcpy(out->px + (size_t)row * w * 4, (BYTE *)m.pData + (size_t)(y + row) * m.RowPitch + (size_t)x * 4, (size_t)w * 4);
            out->w = w; out->h = h;
            ok = 1;
        } else {
            snprintf(why, why_n, "empty crop");
        }
        ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)stage, 0);
    }
release_frame:
    IDXGIOutputDuplication_ReleaseFrame(dup);
done:
    if (stage) ID3D11Texture2D_Release(stage);
    if (tex) ID3D11Texture2D_Release(tex);
    if (res) IDXGIResource_Release(res);
    if (dup) IDXGIOutputDuplication_Release(dup);
    if (op1) IDXGIOutput1_Release(op1);
    if (ctx) ID3D11DeviceContext_Release(ctx);
    if (dev) ID3D11Device_Release(dev);
    if (op) IDXGIOutput_Release(op);
    if (ad) IDXGIAdapter1_Release(ad);
    if (fac) IDXGIFactory1_Release(fac);
    return ok;
}

/* ---------- capture: GDI ---------- */
static int capture_gdi(RECT r, image *out, char *why, size_t why_n)
{
    int w = r.right - r.left, h = r.bottom - r.top, ok = 0;
    HDC scr, mem;
    HBITMAP bmp, old;
    BITMAPINFO bi;
    if (w <= 0 || h <= 0) { snprintf(why, why_n, "empty window"); return 0; }
    scr = GetDC(NULL);
    mem = CreateCompatibleDC(scr);
    bmp = CreateCompatibleBitmap(scr, w, h);
    old = (HBITMAP)SelectObject(mem, bmp);
    if (BitBlt(mem, 0, 0, w, h, scr, r.left, r.top, SRCCOPY | CAPTUREBLT)) {
        memset(&bi, 0, sizeof bi);
        bi.bmiHeader.biSize = sizeof bi.bmiHeader;
        bi.bmiHeader.biWidth = w; bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32; bi.bmiHeader.biCompression = BI_RGB;
        out->px = (BYTE *)malloc((size_t)w * h * 4);
        SelectObject(mem, old);
        if (out->px && GetDIBits(mem, bmp, 0, (UINT)h, out->px, &bi, DIB_RGB_COLORS) == h) {
            out->w = w; out->h = h; ok = 1;
        } else {
            free(out->px); out->px = NULL;
            snprintf(why, why_n, "GetDIBits failed");
        }
    } else {
        SelectObject(mem, old);
        snprintf(why, why_n, "BitBlt failed %lu", GetLastError());
    }
    DeleteObject(bmp); DeleteDC(mem); ReleaseDC(NULL, scr);
    return ok;
}

static int window_rect(HWND w, RECT *r)
{
    POINT tl = { 0, 0 };
    RECT c;
    if (!w || !GetClientRect(w, &c) || !ClientToScreen(w, &tl)) return 0;
    r->left = tl.x; r->top = tl.y; r->right = tl.x + c.right; r->bottom = tl.y + c.bottom;
    return r->right > r->left && r->bottom > r->top;
}

/* Returns 1 and fills im; method names what worked. */
static int take_shot(image *im, char *method, size_t mn, char *why, size_t wn)
{
    RECT r;
    char w1[160] = "", w2[160] = "";
    HWND w = game_window();
    typedef HANDLE (WINAPI *set_ctx_fn)(HANDLE);
    set_ctx_fn set_ctx = (set_ctx_fn)(void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "SetThreadDpiAwarenessContext");
    HANDLE oldctx = NULL;
    if (set_ctx) oldctx = set_ctx((HANDLE)(INT_PTR)-4); /* per monitor v2: real pixels */
    if (!window_rect(w, &r)) {
        r.left = 0; r.top = 0; r.right = GetSystemMetrics(SM_CXSCREEN); r.bottom = GetSystemMetrics(SM_CYSCREEN);
    }
    memset(im, 0, sizeof *im);
    if (capture_dxgi(r, im, w1, sizeof w1)) {
        if (!looks_black(im)) { snprintf(method, mn, "dxgi"); goto ok; }
        snprintf(w1, sizeof w1, "black frame");
        free(im->px); memset(im, 0, sizeof *im);
    }
    if (capture_gdi(r, im, w2, sizeof w2)) {
        if (!looks_black(im)) { snprintf(method, mn, "gdi"); goto ok; }
        snprintf(w2, sizeof w2, "black frame");
        free(im->px); memset(im, 0, sizeof *im);
    }
    snprintf(why, wn, "dxgi: %s; gdi: %s", w1, w2);
    if (set_ctx && oldctx) set_ctx(oldctx);
    return 0;
ok:
    if (w1[0]) snprintf(why, wn, "dxgi: %s", w1);
    if (set_ctx && oldctx) set_ctx(oldctx);
    return 1;
}

/* ---------- JPEG via WIC ---------- */
static int save_jpeg(const image *im, const wchar_t *path, int quality, char *why, size_t wn)
{
    IWICImagingFactory *fac = NULL;
    IWICStream *st = NULL;
    IWICBitmapEncoder *enc = NULL;
    IWICBitmapFrameEncode *fr = NULL;
    IPropertyBag2 *props = NULL;
    BYTE *bgr = NULL;
    HRESULT hr;
    int ok = 0;
    UINT stride = (UINT)((im->w * 3 + 3) & ~3);
    WICPixelFormatGUID fmt;

    hr = CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&fac);
    if (FAILED(hr)) { snprintf(why, wn, "WIC %08lx", (unsigned long)hr); goto done; }
    if (FAILED(hr = IWICImagingFactory_CreateStream(fac, &st))) goto fail;
    if (FAILED(hr = IWICStream_InitializeFromFilename(st, path, GENERIC_WRITE))) goto fail;
    if (FAILED(hr = IWICImagingFactory_CreateEncoder(fac, &GUID_ContainerFormatJpeg, NULL, &enc))) goto fail;
    if (FAILED(hr = IWICBitmapEncoder_Initialize(enc, (IStream *)st, WICBitmapEncoderNoCache))) goto fail;
    if (FAILED(hr = IWICBitmapEncoder_CreateNewFrame(enc, &fr, &props))) goto fail;
    if (props) {
        PROPBAG2 opt;
        VARIANT v;
        memset(&opt, 0, sizeof opt);
        opt.pstrName = (LPOLESTR)L"ImageQuality";
        VariantInit(&v);
        v.vt = VT_R4;
        v.fltVal = (float)quality / 100.0f;
        IPropertyBag2_Write(props, 1, &opt, &v);
    }
    if (FAILED(hr = IWICBitmapFrameEncode_Initialize(fr, props))) goto fail;
    if (FAILED(hr = IWICBitmapFrameEncode_SetSize(fr, (UINT)im->w, (UINT)im->h))) goto fail;
    fmt = GUID_WICPixelFormat24bppBGR;
    if (FAILED(hr = IWICBitmapFrameEncode_SetPixelFormat(fr, &fmt))) goto fail;
    if (!IsEqualGUID(&fmt, &GUID_WICPixelFormat24bppBGR)) { snprintf(why, wn, "encoder wants another pixel format"); goto done; }
    bgr = (BYTE *)malloc((size_t)stride * im->h);
    if (!bgr) { snprintf(why, wn, "out of memory"); goto done; }
    {
        int x, y;
        for (y = 0; y < im->h; y++) {
            const BYTE *s = im->px + (size_t)y * im->w * 4;
            BYTE *d = bgr + (size_t)y * stride;
            for (x = 0; x < im->w; x++) { d[0] = s[0]; d[1] = s[1]; d[2] = s[2]; d += 3; s += 4; }
        }
    }
    if (FAILED(hr = IWICBitmapFrameEncode_WritePixels(fr, (UINT)im->h, stride, stride * (UINT)im->h, bgr))) goto fail;
    if (FAILED(hr = IWICBitmapFrameEncode_Commit(fr))) goto fail;
    if (FAILED(hr = IWICBitmapEncoder_Commit(enc))) goto fail;
    ok = 1;
    goto done;
fail:
    snprintf(why, wn, "JPEG encode %08lx", (unsigned long)hr);
done:
    free(bgr);
    if (props) IPropertyBag2_Release(props);
    if (fr) IWICBitmapFrameEncode_Release(fr);
    if (enc) IWICBitmapEncoder_Release(enc);
    if (st) IWICStream_Release(st);
    if (fac) IWICImagingFactory_Release(fac);
    return ok;
}

/* ---------- files ---------- */
static int write_file_atomic(const wchar_t *path, const char *data, size_t n)
{
    wchar_t tmp[MAX_PATH + 8];
    FILE *f;
    _snwprintf(tmp, MAX_PATH + 8, L"%ls.tmp", path);
    tmp[MAX_PATH + 7] = 0;
    f = _wfopen(tmp, L"wb");
    if (!f) return 0;
    if (fwrite(data, 1, n, f) != n) { fclose(f); DeleteFileW(tmp); return 0; }
    fclose(f);
    return MoveFileExW(tmp, path, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) != 0;
}

static char *read_file(const wchar_t *path, size_t *n_out)
{
    FILE *f = _wfopen(path, L"rb");
    char *buf;
    long n;
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    n = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (n < 0 || n > 4 * 1024 * 1024) { fclose(f); return NULL; }
    buf = (char *)malloc((size_t)n + 1);
    if (!buf) { fclose(f); return NULL; }
    if (fread(buf, 1, (size_t)n, f) != (size_t)n) { fclose(f); free(buf); return NULL; }
    fclose(f);
    buf[n] = 0;
    if (n_out) *n_out = (size_t)n;
    return buf;
}

static int make_dirs(const wchar_t *path)
{
    wchar_t buf[MAX_PATH];
    wchar_t *p;
    wcsncpy(buf, path, MAX_PATH - 1);
    buf[MAX_PATH - 1] = 0;
    for (p = buf + 3; *p; p++) {
        if (*p == L'\\' || *p == L'/') {
            wchar_t c = *p;
            *p = 0;
            CreateDirectoryW(buf, NULL);
            *p = c;
        }
    }
    CreateDirectoryW(buf, NULL);
    return GetFileAttributesW(buf) != INVALID_FILE_ATTRIBUTES;
}

static void json_escape(const char *in, char *out, size_t n)
{
    size_t o = 0;
    for (; *in && o + 7 < n; in++) {
        unsigned char c = (unsigned char)*in;
        if (c == '"' || c == '\\') { out[o++] = '\\'; out[o++] = (char)c; }
        else if (c < 0x20) o += (size_t)snprintf(out + o, n - o, "\\u%04x", c);
        else out[o++] = (char)c;
    }
    out[o] = 0;
}

/* How often "key": value is in there. vi_body writes its JSON over several lines, with a space after each colon. */
static int count_field(const char *s, const char *key, const char *value)
{
    int n = 0;
    size_t kl = strlen(key), vl = strlen(value);
    while ((s = strstr(s, key)) != NULL) {
        s += kl;
        s += strspn(s, " \t\r\n");
        if (*s != ':') continue;
        s++;
        s += strspn(s, " \t\r\n");
        if (!strncmp(s, value, vl)) n++;
    }
    return n;
}

/* Ask vi_body; returns its JSON (malloc) or NULL. */
static char *ask_body(const char *nonce, const char *report_name)
{
    wchar_t req[MAX_PATH], ans[MAX_PATH];
    char body[512], want[64];
    DWORD start;
    int n;
    if (g_wait_body_ms <= 0 || GetFileAttributesW(g_body_dir) == INVALID_FILE_ATTRIBUTES) return NULL;
    _snwprintf(req, MAX_PATH, L"%ls\\clip_report_request.json", g_body_dir);
    _snwprintf(ans, MAX_PATH, L"%ls\\clip_report_state.json", g_body_dir);
    req[MAX_PATH - 1] = ans[MAX_PATH - 1] = 0;
    n = snprintf(body, sizeof body, "{\"schema_version\":1,\"nonce\":\"%s\",\"report\":\"%s\"}\n", nonce, report_name);
    if (!write_file_atomic(req, body, (size_t)n)) return NULL;
    snprintf(want, sizeof want, "\"%s\"", nonce);
    start = GetTickCount();
    while (GetTickCount() - start < (DWORD)g_wait_body_ms) {
        char *s;
        if (WaitForSingleObject(g_quit, 100) == WAIT_OBJECT_0) return NULL;
        s = read_file(ans, NULL);
        if (s) {
            if (count_field(s, "\"nonce\"", want)) {
                size_t l = strlen(s);
                while (l && (s[l - 1] == '\n' || s[l - 1] == '\r' || s[l - 1] == ' ')) s[--l] = 0;
                if (l && s[l - 1] == '}') return s; /* complete file */
            }
            free(s);
        }
    }
    return NULL;
}

/* ---------- the report's parts ---------- */
typedef struct { char *s; size_t n, cap; } text;
static void put(text *t, const char *fmt, ...)
{
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf(NULL, 0, fmt, ap);
    va_end(ap);
    if (n < 0) return;
    if (t->n + (size_t)n + 1 > t->cap) {
        size_t cap = (t->n + (size_t)n + 1) * 2;
        char *p = (char *)realloc(t->s, cap);
        if (!p) return;
        t->s = p; t->cap = cap;
    }
    va_start(ap, fmt);
    vsnprintf(t->s + t->n, t->cap - t->n, fmt, ap);
    va_end(ap);
    t->n += (size_t)n;
}

/* What is missing: as a JSON list, and the first one in words for the screen. */
typedef struct { int n; char s[800], first[120]; } gaps;
static void miss(gaps *g, const char *what)
{
    size_t l = strlen(g->s);
    if (!g->n++) snprintf(g->first, sizeof g->first, "%s", what);
    snprintf(g->s + l, sizeof g->s - l, "%s\"%s\"", l ? ", " : "", what);
}

/* Past the JSON value at s (spaces before it are fine); stops at the end of the text. */
static const char *json_skip(const char *s)
{
    int depth = 0;
    for (; *s; s++) {
        if (*s == '"') {
            for (s++; *s && *s != '"'; s++) if (*s == '\\' && s[1]) s++;
            if (!*s) return s;
            if (!depth) return s + 1;
        } else if (*s == '{' || *s == '[') depth++;
        else if (*s == '}' || *s == ']') { if (!depth) return s; if (!--depth) return s + 1; }
        else if (*s == ',' && !depth) return s;
    }
    return s;
}

/* The value of a key of the object at s itself, not of the objects inside it. NULL: not there. */
static const char *json_get(const char *s, const char *key)
{
    size_t l = strlen(key);
    if (!s || *(s += strspn(s, " \t\r\n")) != '{') return NULL;
    for (s++;;) {
        const char *k, *e;
        s += strspn(s, " \t\r\n,");
        if (*s != '"') return NULL;
        k = s + 1;
        e = json_skip(s);
        s = e + strspn(e, " \t\r\n");
        if (*s != ':') return NULL;
        s++;
        s += strspn(s, " \t\r\n");
        if ((size_t)(e - k) == l + 1 && !strncmp(k, key, l)) return s;
        s = json_skip(s);
    }
}

static void json_text(const char *v, char *out, size_t n)
{
    size_t o = 0;
    if (v && *v == '"') for (v++; *v && *v != '"' && o + 1 < n; v++) out[o++] = *v;
    out[o] = 0;
}

static int count_pairs(const char *obj)
{
    int n = 0;
    const char *s = obj + 1, *end = json_skip(obj) - 1;
    while (s < end) {
        s += strspn(s, " \t\r\n,");
        if (*s != '"') break;
        s = json_skip(s);
        s += strspn(s, " \t\r\n:");
        s = json_skip(s);
        n++;
    }
    return n;
}

/* clip-report-names.txt: ITEM <tab> name <tab> colour <tab> model, sorted by ITEM (8 hex digits). */
static char *g_names;
static size_t g_names_len;
static int names_load(void)
{
    if (!g_names) {
        g_names = read_file(g_names_path, NULL);
        g_names_len = g_names ? strlen(g_names) : 0;
    }
    return g_names_len > 0;
}
static void name_of(unsigned item, char *name, char *colour, char *model, size_t each)
{
    size_t lo = 0, hi = g_names_len;
    char *out[3];
    int i;
    out[0] = name; out[1] = colour; out[2] = model;
    name[0] = colour[0] = model[0] = 0;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2, a = mid;
        unsigned v;
        while (a > lo && g_names[a - 1] != '\n') a--;
        v = (unsigned)strtoul(g_names + a, NULL, 16);
        if (v == item) {
            const char *p = g_names + a + strcspn(g_names + a, "\t\n");
            for (i = 0; i < 3 && *p == '\t'; i++) {
                size_t l = strcspn(++p, "\t\r\n");
                snprintf(out[i], each, "%.*s", (int)l, p);
                p += l;
            }
            return;
        }
        if (v < item) { lo = mid + strcspn(g_names + mid, "\n"); if (lo < hi) lo++; }
        else hi = a;
    }
}

/* Writes the clothes of a "worn" list by name and id. Parts of the body are left out. -1: no list. */
static int put_clothes(text *r, const char *list)
{
    int n = 0;
    const char *s;
    if (!list || *list != '[') return -1;
    put(r, "[");
    for (s = list + 1;;) {
        char item[16], slot[16], variant[16], label[80], nm[160], col[100], mod[100], jn[330], jc[210], jm[210];
        const char *b;
        s += strspn(s, " \t\r\n,");
        if (*s != '{') break;
        b = json_get(s, "body_slot");
        if (!b || strncmp(b, "true", 4)) {
            json_text(json_get(s, "item"), item, sizeof item);
            json_text(json_get(s, "slot"), slot, sizeof slot);
            json_text(json_get(s, "variant"), variant, sizeof variant);
            json_text(json_get(s, "label"), label, sizeof label);
            name_of((unsigned)strtoul(item, NULL, 16), nm, col, mod, sizeof mod);
            if (!nm[0]) snprintf(nm, sizeof nm, "%s", label[0] ? label : "name not known");
            json_escape(nm, jn, sizeof jn); json_escape(col, jc, sizeof jc); json_escape(mod, jm, sizeof jm);
            put(r, "%s\n    {\"name\": \"%s\", \"colour\": \"%s\", \"item\": \"%s\", \"slot\": \"%s\", \"variant\": \"%s\", \"model\": \"%s\"}",
                n ? "," : "", jn, jc, item, slot, variant, jm);
            n++;
        }
        s = json_skip(s);
    }
    put(r, "%s]", n ? "\n  " : "");
    return n;
}

/* ---------- where the player is: natives, on VISE's tick ---------- */
#define N_PLAYER_PED_ID   0x6471F11FF69D8A77ULL
#define N_ENTITY_COORDS   0x6C660BB25792A0F9ULL
#define N_ENTITY_MODEL    0x6DEF2C9A2589560CULL
#define N_INTERIOR        0xA89B909E4BE89767ULL
#define N_STREET          0x4B3E1B3FD14BEF8DULL /* pos (16 bytes), u32 *street, u32 *crossing: read from its code */
#define N_CLOCK_HOURS     0x3D4E6E6637D30DF7ULL
#define N_CLOCK_MINUTES   0x47DC2440B1E9DDCEULL
#define N_VISE_TEXT_LABEL 0x5649534554584C47ULL /* u32 label, char *out, i32 size -> i32 length */
typedef struct {
    int ok, interior, hour, minute;
    float x, y, z;
    unsigned model, street_id;
    char street[128], crossing[128];
} place;
static place g_place;
static volatile LONG g_place_want;
static HANDLE g_place_done;

static int native(uint64_t hash, vise_native_ctx_v1 *c, int argc, uint64_t a0, uint64_t a1, uint64_t a2, uint64_t a3)
{
    memset(c, 0, sizeof *c);
    c->size = sizeof *c;
    c->arg_count = (uint32_t)argc;
    c->args[0] = a0; c->args[1] = a1; c->args[2] = a2; c->args[3] = a3;
    return g_host->invoke_native(g_host->ctx, hash, c) == VISE_OK;
}

static void words_of(unsigned label, char *out, size_t n)
{
    vise_native_ctx_v1 c;
    static char buf[512];
    out[0] = 0;
    memset(buf, 0, sizeof buf);
    if (label && native(N_VISE_TEXT_LABEL, &c, 3, label, (uint64_t)(uintptr_t)buf, 511, 0) && (int32_t)c.returns[0] > 0)
        snprintf(out, n, "%s", buf);
}

static void VISE_CALL on_tick(void *user, double dt)
{
    vise_native_ctx_v1 c;
    uint64_t lo, hi, p0, p1;
    static uint32_t street[4], crossing[4];
    place q;
    (void)user; (void)dt;
    if (!g_place_want) return;
    memset(&q, 0, sizeof q);
    if (native(N_PLAYER_PED_ID, &c, 0, 0, 0, 0, 0) && c.return_count >= 2 && (c.returns[0] || c.returns[1])) {
        lo = c.returns[0]; hi = c.returns[1];
        if (native(N_ENTITY_COORDS, &c, 3, lo, hi, 1, 0) && c.return_count >= 2) {
            p0 = c.returns[0]; p1 = c.returns[1] & 0xFFFFFFFFu;
            memcpy(&q.x, &p0, 4); memcpy(&q.y, (char *)&p0 + 4, 4); memcpy(&q.z, &p1, 4);
            q.ok = q.x > -100000.0f && q.x < 100000.0f && q.y > -100000.0f && q.y < 100000.0f && (q.x != 0.0f || q.y != 0.0f);
            if (q.ok) {
                street[0] = crossing[0] = 0;
                if (native(N_STREET, &c, 4, p0, p1, (uint64_t)(uintptr_t)street, (uint64_t)(uintptr_t)crossing)) {
                    q.street_id = street[0];
                    words_of(street[0], q.street, sizeof q.street);
                    words_of(crossing[0], q.crossing, sizeof q.crossing);
                }
            }
        }
        if (native(N_ENTITY_MODEL, &c, 2, lo, hi, 0, 0)) q.model = (unsigned)c.returns[0];
        if (native(N_INTERIOR, &c, 2, lo, hi, 0, 0)) q.interior = (int)(int32_t)c.returns[0];
    }
    if (native(N_CLOCK_HOURS, &c, 0, 0, 0, 0, 0)) q.hour = (int)(int32_t)c.returns[0];
    if (native(N_CLOCK_MINUTES, &c, 0, 0, 0, 0, 0)) q.minute = (int)(int32_t)c.returns[0];
    if (InterlockedCompareExchange(&g_place_want, 0, 1) == 1) { g_place = q; SetEvent(g_place_done); }
}

static void ask_place(place *out)
{
    memset(out, 0, sizeof *out);
    if (!vise_handle_valid(g_tick_h)) return;
    ResetEvent(g_place_done);
    InterlockedExchange(&g_place_want, 1);
    if (WaitForSingleObject(g_place_done, 2000) == WAIT_OBJECT_0) *out = g_place;
    else if (InterlockedExchange(&g_place_want, 0) == 0 && WaitForSingleObject(g_place_done, 500) == WAIT_OBJECT_0) *out = g_place;
}

/* ---------- checks on what was written ---------- */
static int same_on_disk(const wchar_t *path, const char *want, size_t n)
{
    char *s = read_file(path, NULL);
    int ok = s && strlen(s) == n && !memcmp(s, want, n);
    free(s);
    return ok;
}

static int whole_jpeg(const wchar_t *path)
{
    unsigned char h[2] = { 0 }, t[2] = { 0 };
    FILE *f = _wfopen(path, L"rb");
    int ok = 0;
    if (!f) return 0;
    if (fread(h, 1, 2, f) == 2 && !fseek(f, -2, SEEK_END) && fread(t, 1, 2, f) == 2)
        ok = h[0] == 0xFF && h[1] == 0xD8 && t[0] == 0xFF && t[1] == 0xD9;
    fclose(f);
    return ok;
}

/* ---------- spoken lines from other mods ---------- */
/* Mods that let her speak say so in vise.log, each in its own words, but always with "voice" and the game's code:
 *   [ViceHook] [OStimGTA] Voice line (slow): "Mm." 1C8D3A86:1 asked      then  Voice line: "Mm." said, ... | did not start
 *   better_shower: voice (during): 1C8D3A86:1 asked                      then  voice: 1C8D3A86:1 heard ... | said ... | did not start
 */
enum { V_ASKED, V_HEARD, V_SILENT };
typedef struct { DWORD at; int state; char mod[48], moment[24], code[20], line[260]; } spoken;
#define SPOKEN_MAX 16
#define SPOKEN_AGE_MS 180000u
static spoken g_spoken[SPOKEN_MAX]; /* newest first, under g_voice_cs */
static int g_spoken_n;
static char *g_lines;

static void subtitle_of(const char *code, char *out, size_t n)
{
    char want[24];
    const char *p;
    out[0] = 0;
    if (!g_lines) g_lines = read_file(g_lines_path, NULL);
    if (!g_lines) return;
    snprintf(want, sizeof want, "\n%s\t", code);
    p = strstr(g_lines, want);
    if (p) { p += strlen(want); snprintf(out, n, "%.*s", (int)strcspn(p, "\r\n"), p); }
}

static const char *find_code(const char *s, char *out, size_t n) /* 8 hex digits, a colon, a number */
{
    const char *p;
    for (p = s; *p; p++) {
        size_t h, d;
        if (p > s && isalnum((unsigned char)p[-1])) continue;
        h = strspn(p, "0123456789ABCDEFabcdef");
        if (h != 8 || p[8] != ':') continue;
        d = strspn(p + 9, "0123456789");
        if (!d || d > 3) continue;
        snprintf(out, n, "%.*s", (int)(9 + d), p);
        _strupr(out);
        return p;
    }
    return NULL;
}

static const char *find_word(const char *s, const char *word) /* any case */
{
    size_t l = strlen(word);
    for (; *s; s++) if (!_strnicmp(s, word, l)) return s;
    return NULL;
}

static void voice_log_line(char *s)
{
    spoken v = { 0 };
    char *q, *e, *after, *paren;
    const char *word, *c;
    if (!find_word(s, "voice") || strstr(s, "clip-report")) return;
    while (*s == '[') { /* [INFO] [ViceHook] [OStimGTA]: the last one is the mod */
        e = strchr(s, ']');
        if (!e) return;
        snprintf(v.mod, sizeof v.mod, "%.*s", (int)(e - s - 1), s + 1);
        s = e + 1 + strspn(e + 1, " ");
    }
    word = find_word(s, "voice");
    if (!word) return;
    if (word != s) { /* "better_shower: voice ..." */
        e = strchr(s, ':');
        if (!e || e > word || strspn(e + 1, " ") != (size_t)(word - e - 1)) return;
        snprintf(v.mod, sizeof v.mod, "%.*s", (int)(e - s), s);
    }
    if (!strcmp(v.mod, "OStimGTA")) strcpy(v.mod, "Immersive OStim");
    else if (!strcmp(v.mod, "better_shower")) strcpy(v.mod, "Immersive Showers");
    after = (char *)word;
    q = strchr(word, '"'); /* the words, when the mod writes them */
    if (q && (e = strrchr(q + 1, '"')) != NULL) { snprintf(v.line, sizeof v.line, "%.*s", (int)(e - q - 1), q + 1); after = e + 1; }
    c = find_code(after, v.code, sizeof v.code);
    if (!c && !v.line[0]) return;
    if (c) after = (char *)c + strlen(v.code);
    paren = strchr(word, '(');
    if (paren && paren < (q ? q : after) && (e = strchr(paren, ')')) != NULL) snprintf(v.moment, sizeof v.moment, "%.*s", (int)(e - paren - 1), paren + 1);

    EnterCriticalSection(&g_voice_cs);
    if (c && find_word(after, " asked")) {
        if (!v.line[0]) subtitle_of(v.code, v.line, sizeof v.line);
        v.at = GetTickCount();
        memmove(g_spoken + 1, g_spoken, sizeof g_spoken - sizeof g_spoken[0]);
        g_spoken[0] = v;
        if (g_spoken_n < SPOKEN_MAX) g_spoken_n++;
    } else {
        int i, to = find_word(after, "did not start") || find_word(after, "not said") ? V_SILENT
                  : find_word(after, " heard") || find_word(after, " said") ? V_HEARD : -1;
        for (i = 0; to >= 0 && i < g_spoken_n; i++)
            if (!strcmp(g_spoken[i].mod, v.mod) && (c ? !strcmp(g_spoken[i].code, v.code) : !strcmp(g_spoken[i].line, v.line))) { g_spoken[i].state = to; break; }
    }
    LeaveCriticalSection(&g_voice_cs);
}

/* What was added to vise.log since the last look. Only the key thread comes here. */
static void follow_log(void)
{
    static LONGLONG at;
    static char rest[4096]; /* a line of which only the start was there */
    static size_t rest_n;
    static int skipping;
    static char buf[65536];
    LARGE_INTEGER size, pos;
    HANDLE f = CreateFileW(g_log_path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    DWORD got;
    int rounds;
    if (f == INVALID_HANDLE_VALUE) return;
    if (GetFileSizeEx(f, &size)) {
        if (size.QuadPart < at) { at = 0; rest_n = 0; skipping = 0; } /* a new log */
        pos.QuadPart = at;
        if (size.QuadPart > at && SetFilePointerEx(f, pos, NULL, FILE_BEGIN))
            for (rounds = 0; rounds < 16 && ReadFile(f, buf, sizeof buf, &got, NULL) && got; rounds++) {
                DWORD i;
                at += got;
                for (i = 0; i < got; i++) {
                    if (buf[i] == '\n') {
                        if (!skipping) { rest[rest_n] = 0; if (rest_n && rest[rest_n - 1] == '\r') rest[rest_n - 1] = 0; voice_log_line(rest); }
                        rest_n = 0; skipping = 0;
                    } else if (rest_n + 1 < sizeof rest) rest[rest_n++] = buf[i];
                    else skipping = 1;
                }
            }
    }
    CloseHandle(f);
}

/* The lines before this press, newest first. Gives the newest one that was heard back in words. */
static int put_spoken(text *r, DWORD press, char *last, size_t last_n)
{
    static const char *STATE[] = { "asked", "heard", "did not start" };
    spoken v[SPOKEN_MAX];
    int i, n, out = 0;
    last[0] = 0;
    EnterCriticalSection(&g_voice_cs);
    n = g_spoken_n;
    memcpy(v, g_spoken, sizeof v);
    LeaveCriticalSection(&g_voice_cs);
    put(r, "[");
    for (i = 0; i < n; i++) {
        char l[600], m[120], w[60];
        DWORD ago = press - v[i].at;
        if ((int)ago < 0 || ago > SPOKEN_AGE_MS) continue;
        json_escape(v[i].line[0] ? v[i].line : "subtitle not known", l, sizeof l);
        json_escape(v[i].mod, m, sizeof m);
        json_escape(v[i].moment, w, sizeof w);
        put(r, "%s\n    {\"seconds_before\": %.1f, \"mod\": \"%s\", \"subtitle\": \"%s\", \"code\": \"%s\", \"moment\": \"%s\", \"state\": \"%s\"}",
            out++ ? "," : "", ago / 1000.0, m, l, v[i].code, w, STATE[v[i].state]);
        if (!last[0] && v[i].state != V_SILENT) snprintf(last, last_n, "%s: %s", v[i].mod, v[i].line[0] ? v[i].line : v[i].code);
    }
    put(r, "%s]", out ? "\n  " : "");
    return out;
}

#include "bundle.h"

static void do_report(void)
{
    SYSTEMTIME lt, ut;
    wchar_t dir[MAX_PATH], path[MAX_PATH];
    char name[64], nonce[48], method[16] = "none", why[400] = "", jwhy[900], jout[MAX_PATH * 3], lead[32];
    char *body = NULL;
    text r = { 0 };
    gaps bad = { 0 };
    place pl;
    image im;
    int shot = 0, saved_jpg = 0, pieces = -1, shown = -1, sliders = 0, num, w0 = 0, h0 = 0;
    DWORD t0 = GetTickCount(), press = g_last_take;
    char last_line[330] = "";
    int spoke, sent;
    FILETIME pressed;

    num = (int)InterlockedIncrement(&g_count);
    GetLocalTime(&lt);
    GetSystemTime(&ut);
    GetSystemTimeAsFileTime(&pressed);
    snprintf(name, sizeof name, "%04u-%02u-%02u_%02u-%02u-%02u_%03d", lt.wYear, lt.wMonth, lt.wDay, lt.wHour, lt.wMinute, lt.wSecond, num);
    snprintf(nonce, sizeof nonce, "%lu-%d", (unsigned long)GetCurrentProcessId(), num);

    shot = take_shot(&im, method, sizeof method, why, sizeof why);
    if (shot) { w0 = im.w; h0 = im.h; }

    _snwprintf(dir, MAX_PATH, L"%ls\\%hs", g_out_dir, name);
    dir[MAX_PATH - 1] = 0;
    if (!make_dirs(dir)) {
        logf_(VISE_LOG_ERROR, "clip-report: cannot make folder %ls (error %lu)", dir, GetLastError());
        set_toast(12000, 1, "Clip report %d FAILED: cannot write to the reports folder", num);
        if (shot) free(im.px);
        return;
    }
    if (shot) {
        char jw[200] = "";
        downscale(&im, g_max_width);
        _snwprintf(path, MAX_PATH, L"%ls\\shot.jpg", dir);
        path[MAX_PATH - 1] = 0;
        saved_jpg = save_jpeg(&im, path, g_quality, jw, sizeof jw);
        if (!saved_jpg) { strncat(why, why[0] ? "; " : "", sizeof why - strlen(why) - 1); strncat(why, jw, sizeof why - strlen(why) - 1); }
        free(im.px);
    }
    /* The shot is taken: the note may show now (it will not be in the picture). */
    set_toast(8000, 0, "Clip report %d: reading clothes, body and place...", num);

    body = ask_body(nonce, name);
    if (body) {
        _snwprintf(path, MAX_PATH, L"%ls\\body.json", dir);
        path[MAX_PATH - 1] = 0;
        write_file_atomic(path, body, strlen(body));
    }

    ask_place(&pl);
    lead[0] = 0;
    if (!body) {
        wchar_t asi[MAX_PATH];
        _snwprintf(asi, MAX_PATH, L"%ls\\plugins\\vi_body.asi", g_root);
        asi[MAX_PATH - 1] = 0;
        if (GetFileAttributesW(g_body_dir) != INVALID_FILE_ATTRIBUTES || GetFileAttributesW(asi) != INVALID_FILE_ATTRIBUTES)
            miss(&bad, "clothes and body: the CBBE mod did not answer");
    } else {
        const char *w = json_get(body, "worn"), *si = json_get(body, "stand_in"), *m = json_get(json_get(body, "shown_body"), "morphs");
        json_text(json_get(body, "lead"), lead, sizeof lead);
        if (!lead[0]) miss(&bad, "character");
        if (!w || *w != '[' || !strchr(w, '{')) miss(&bad, "clothes: empty list");
        if (!m || *m != '{' || m[1 + strspn(m + 1, " \t\r\n")] == '}') miss(&bad, "body sliders");
        else sliders = count_pairs(m);
        if (!si) miss(&bad, "clothes on the character in the wardrobe: CBBE build too old");
    }
    if (!pl.ok) miss(&bad, "place");
    if (!saved_jpg) miss(&bad, "picture");
    names_load(); /* testers have no name table: item ids only, which is enough */

    json_escape(why, jwhy, sizeof jwhy);
    {
        char od[MAX_PATH * 3];
        WideCharToMultiByte(CP_UTF8, 0, g_out_dir, -1, od, sizeof od, NULL, NULL);
        json_escape(od, jout, sizeof jout);
    }
    put(&r, "{\n  \"schema_version\": 2,\n  \"tool\": \"clip-report " CR_VERSION "\",\n  \"number\": %d,\n", num);
    put(&r, "  \"local_time\": \"%04u-%02u-%02u %02u:%02u:%02u\",\n  \"utc\": \"%04u-%02u-%02uT%02u:%02u:%02uZ\",\n",
        lt.wYear, lt.wMonth, lt.wDay, lt.wHour, lt.wMinute, lt.wSecond, ut.wYear, ut.wMonth, ut.wDay, ut.wHour, ut.wMinute, ut.wSecond);
    put(&r, "  \"folder\": \"%s\",\n  \"out_dir\": \"%s\",\n  \"key\": \"%s\",\n", name, jout, g_key_name);
    put(&r, "  \"complete\": %s,\n  \"missing\": [%s],\n", bad.n ? "false" : "true", bad.n ? bad.s : "");
    put(&r, "  \"screenshot\": %s,\n  \"capture\": \"%s\",\n  \"captured_size\": [%d, %d],\n  \"capture_notes\": \"%s\",\n",
        saved_jpg ? "\"shot.jpg\"" : "null", method, w0, h0, jwhy);
    put(&r, "  \"character\": %s%s%s,\n", lead[0] ? "\"" : "", lead[0] ? lead : "null", lead[0] ? "\"" : "");
    if (pl.ok) {
        char st[600], cr[600];
        json_escape(pl.street, st, sizeof st);
        json_escape(pl.crossing, cr, sizeof cr);
        put(&r, "  \"place\": {\"x\": %.2f, \"y\": %.2f, \"z\": %.2f, \"street\": \"%s\", \"crossing\": \"%s\", \"street_id\": \"0x%08X\", "
                "\"indoors\": %s, \"interior\": %d, \"game_time\": \"%02d:%02d\", \"player_model\": \"0x%08X\"},\n",
            pl.x, pl.y, pl.z, st, cr, pl.street_id, pl.interior > 0 ? "true" : "false", pl.interior, pl.hour, pl.minute, pl.model);
    } else put(&r, "  \"place\": null,\n");
    put(&r, "  \"voice_lines\": ");
    spoke = put_spoken(&r, press, last_line, sizeof last_line);
    put(&r, ",\n  \"wearing\": ");
    pieces = body ? put_clothes(&r, json_get(body, "worn")) : -1;
    if (pieces < 0) put(&r, "null");
    put(&r, ",\n  \"wardrobe_character_wearing\": ");
    shown = body ? put_clothes(&r, json_get(json_get(body, "stand_in"), "worn")) : -1;
    if (shown < 0) put(&r, "null");
    put(&r, ",\n  \"body_answered\": %s,\n  \"pieces\": %d,\n  \"nonce\": \"%s\",\n  \"took_ms\": %lu,\n  \"cbbe\": ",
        body ? "true" : "false", pieces, nonce, (unsigned long)(GetTickCount() - t0));
    put(&r, "%s", body ? body : "null");
    put(&r, "\n}\n");

    /* Read it all back: only what is on the disk counts. */
    _snwprintf(path, MAX_PATH, L"%ls\\report.json", dir);
    path[MAX_PATH - 1] = 0;
    if (r.s) write_file_atomic(path, r.s, r.n);
    if (!r.s || !same_on_disk(path, r.s, r.n)) miss(&bad, "report.json could not be saved");
    if (body) {
        _snwprintf(path, MAX_PATH, L"%ls\\body.json", dir);
        path[MAX_PATH - 1] = 0;
        if (!same_on_disk(path, body, strlen(body))) miss(&bad, "body.json could not be saved");
    }
    if (saved_jpg) {
        _snwprintf(path, MAX_PATH, L"%ls\\shot.jpg", dir);
        path[MAX_PATH - 1] = 0;
        if (!whole_jpeg(path)) miss(&bad, "the picture is broken");
    }
    sent = send_me(dir, name, r.s, &lt, pressed);
    /* reports.log: one line per report, appended (written last, so the folder is complete). */
    {
        FILE *f;
        _snwprintf(path, MAX_PATH, L"%ls\\reports.log", g_out_dir);
        path[MAX_PATH - 1] = 0;
        f = _wfopen(path, L"ab");
        if (f) {
            fprintf(f, "%04u-%02u-%02uT%02u:%02u:%02uZ\t%s\tshot=%s\tbody=%s\tpieces=%d\tshown=%d\tsliders=%d\t%s%s\tlines=%d%s%s\n",
                    ut.wYear, ut.wMonth, ut.wDay, ut.wHour, ut.wMinute, ut.wSecond, name,
                    saved_jpg ? method : "none", body ? "yes" : "no", pieces, shown, sliders,
                    bad.n ? "MISSING " : "complete", bad.n ? bad.s : "", spoke, last_line[0] ? "\tlast=" : "", last_line);
            fclose(f);
        }
    }
    logf_(sent ? VISE_LOG_INFO : VISE_LOG_ERROR, "clip-report: %s send-me\\bug-report-%s.zip", sent ? "send this file:" : "could not write", name);
    snprintf(g_last_dir, sizeof g_last_dir, "%s", name);
    snprintf(g_last_method, sizeof g_last_method, "%s", saved_jpg ? method : "none");
    logf_(bad.n ? VISE_LOG_ERROR : VISE_LOG_INFO, "clip-report: report %d in %s %s%s (shot %s, %d clothes, %d on the wardrobe character, %d sliders, %lu ms)%s%s",
          num, name, bad.n ? "is NOT complete, missing: " : "saved and checked", bad.n ? bad.s : "", saved_jpg ? method : "none",
          pieces, shown, sliders, (unsigned long)(GetTickCount() - t0), why[0] ? " - " : "", why);
    if (bad.n)
        set_toast(12000, 1, "Clip report %d is NOT complete. Missing: %s%s", num, bad.first, sent ? " (still send the file in clip-reports\\send-me)" : "");
    else {
        char who[40];
        snprintf(who, sizeof who, "%s", lead);
        if (who[0] >= 'a' && who[0] <= 'z') who[0] = (char)(who[0] - 32);
        if (last_line[0]) set_toast(6000, 0, "Clip report %d saved and checked. Last line: %s", num, last_line);
        else
        set_toast(10000, 0, "Clip report %d saved and checked: picture, %s, %d clothes, %d body sliders, place%s%s. %s%s%s", num, who,
                  shown >= 0 ? shown : pieces, sliders, pl.street[0] ? " " : "", pl.street,
                  sent ? "Send clip-reports\\send-me\\bug-report-" : "The file to send could not be written", sent ? name : "", sent ? ".zip" : "");
    }
    if (g_host && g_host->emit_event) {
        char p[240];
        int n = snprintf(p, sizeof p, "{\"number\":%d,\"folder\":\"%s\",\"screenshot\":%s,\"pieces\":%d,\"complete\":%s}", num, name,
                         saved_jpg ? "true" : "false", pieces, bad.n ? "false" : "true");
        vise_str_view_t ev = { "clip_report.saved", 17 }, pv = { p, (size_t)n };
        g_host->emit_event(g_host->ctx, ev, pv, VISE_EVENT_EMIT_DEFERRED);
    }
    free(r.s);
    free(body);
}

static void write_heartbeat(void)
{
    wchar_t path[MAX_PATH];
    char buf[160];
    SYSTEMTIME ut;
    int n;
    GetSystemTime(&ut);
    if (!make_dirs(g_out_dir)) return;
    _snwprintf(path, MAX_PATH, L"%ls\\heartbeat.txt", g_out_dir);
    path[MAX_PATH - 1] = 0;
    n = snprintf(buf, sizeof buf, "%04u-%02u-%02uT%02u:%02u:%02uZ game running, clip-report " CR_VERSION ", reports this run: %ld\n",
                 ut.wYear, ut.wMonth, ut.wDay, ut.wHour, ut.wMinute, ut.wSecond, g_count);
    write_file_atomic(path, buf, (size_t)n);
}

static DWORD WINAPI worker(LPVOID p)
{
    HANDLE waits[2];
    DWORD last_beat = 0;
    (void)p;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    waits[0] = g_quit; waits[1] = g_wake;
    for (;;) {
        DWORD r = WaitForMultipleObjects(2, waits, FALSE, 5000);
        if (r == WAIT_OBJECT_0) break;
        if (GetTickCount() - last_beat >= 60000 || last_beat == 0) {
            write_heartbeat();
            last_beat = GetTickCount();
        }
        while (InterlockedExchange(&g_pending, 0)) {
            InterlockedExchange(&g_busy, 1);
            do_report();
            InterlockedExchange(&g_busy, 0);
        }
    }
    CoUninitialize();
    return 0;
}

static void request_report(const char *from)
{
    DWORD now = GetTickCount();
    EnterCriticalSection(&g_take_cs); /* VISE's thread and the key thread both come here */
    if (g_last_take && now - g_last_take < 1500) { LeaveCriticalSection(&g_take_cs); return; } /* the same press by the other way */
    if (g_busy || g_pending) {
        LeaveCriticalSection(&g_take_cs);
        logf_(VISE_LOG_INFO, "clip-report: %s ignored, a report is still being made", from);
        return;
    }
    g_last_take = now ? now : 1;
    InterlockedExchange(&g_pending, 1);
    LeaveCriticalSection(&g_take_cs);
    logf_(VISE_LOG_INFO, "clip-report: report asked for by %s", from);
    SetEvent(g_wake);
}

/* ---------- VISE callbacks ---------- */
static void VISE_CALL on_key(void *user, uint32_t vk, int32_t down, uint32_t mods)
{
    (void)user;
    if (vk == g_vk && down && !(mods & VISE_KEY_MOD_REPEAT)) request_report("the key (VISE)");
}

static void VISE_CALL on_take(void *user, vise_str_view_t name, vise_str_view_t payload)
{
    (void)user; (void)name; (void)payload;
    request_report("an event");
}

/* VISE only passes on keys the game window receives. Reading the key itself also catches a press that never got there. */
static DWORD WINAPI poll_keys(LPVOID p)
{
    int was = 1, turn = 0; /* a key already down at start is not a press */
    (void)p;
    GetAsyncKeyState((int)g_vk);
    while (WaitForSingleObject(g_quit, 15) == WAIT_TIMEOUT) {
        SHORT st = GetAsyncKeyState((int)g_vk);
        int is = (st & 0x8000) != 0;
        if ((is && !was) || (!is && !was && (st & 1))) { /* low bit: pressed and let go between two reads */
            if (game_in_view()) request_report("the key (read directly)");
            else logf_(VISE_LOG_INFO, "clip-report: key ignored, the game is not on screen");
        }
        was = is;
        if (++turn >= 12) { turn = 0; follow_log(); } /* about 5 times a second */
    }
    return 0;
}

static void VISE_CALL on_hud(void *user, const vise_draw_api_v1 *d)
{
    char text[256];
    DWORD now = GetTickCount();
    float tw = 0, th = 0, x, y, size;
    int has_px, bad;
    vise_str_view_t v;
    (void)user;
    if (!d) return;
    EnterCriticalSection(&g_toast_cs);
    if (!g_toast[0] || (int)(g_toast_until - now) <= 0) { LeaveCriticalSection(&g_toast_cs); return; }
    strcpy(text, g_toast);
    bad = g_toast_bad;
    LeaveCriticalSection(&g_toast_cs);
    v.data = text; v.len = strlen(text);
    has_px = d->size >= offsetof(vise_draw_api_v1, measure_text_px) + sizeof(void *) && d->draw_text_px && d->measure_text_px;
    size = d->viewport_height > 0 ? d->viewport_height * 0.024f : 24.0f;
    if (size < 16) size = 16;
    if (has_px) d->measure_text_px(d->ctx, v, size, VISE_TEXT_WEIGHT_SEMIBOLD, &tw, &th);
    else if (d->measure_text) d->measure_text(d->ctx, v, 1.4f, &tw, &th);
    if (th <= 0) th = size;
    x = d->viewport_width * 0.5f;
    y = d->viewport_height * 0.12f;
    if (d->draw_rect) d->draw_rect(d->ctx, x - tw * 0.5f - 18, y - 10, tw + 36, th + 20, bad ? 0.55f : 0.05f, 0.05f, 0.07f, bad ? 0.92f : 0.82f, 8.0f);
    if (has_px) d->draw_text_px(d->ctx, x, y, v, size, VISE_TEXT_WEIGHT_SEMIBOLD, 1, 1, 1, 1, VISE_TEXT_ALIGN_CENTER);
    else if (d->draw_text) d->draw_text(d->ctx, x, y, v, 1.4f, 1, 1, 1, 1, VISE_TEXT_ALIGN_CENTER);
}

/* ---------- test hooks (used only by the offline harness) ---------- */
__declspec(dllexport) void cr_test_setup(const wchar_t *out_dir, const wchar_t *body_dir, int wait_ms)
{
    if (out_dir) wcsncpy(g_out_dir, out_dir, MAX_PATH - 1);
    if (body_dir) wcsncpy(g_body_dir, body_dir, MAX_PATH - 1);
    g_wait_body_ms = wait_ms;
    if (body_dir) _snwprintf(g_log_path, MAX_PATH - 1, L"%ls\\vise.log", body_dir);
    g_test_mode = 1;
}
__declspec(dllexport) void cr_test_real_focus(int on) { g_test_mode = on ? 2 : 1; }
__declspec(dllexport) int cr_test_in_view(void) { return game_in_view(); }
__declspec(dllexport) int cr_test_bad(void) { return g_toast_bad; }
__declspec(dllexport) int cr_test_busy(void) { return (int)(g_busy || g_pending); }
__declspec(dllexport) const char *cr_test_last(void) { return g_last_dir; }
__declspec(dllexport) const char *cr_test_method(void) { return g_last_method; }
__declspec(dllexport) const char *cr_test_toast(void) { return g_toast; }
__declspec(dllexport) unsigned cr_test_vk(void) { return g_vk; }
__declspec(dllexport) void cr_test_hud(const vise_draw_api_v1 *d) { on_hud(NULL, d); }

/* ---------- plugin entry ---------- */
#define HAS(field) (host->size >= offsetof(vise_host_api_v1, field) + sizeof(host->field) && host->field)

__declspec(dllexport) vise_status_t VISE_CALL vise_plugin_init(const vise_host_api_v1 *host, vise_plugin_info_v1 *info)
{
    vise_status_t k = VISE_ERR_NOT_SUPPORTED, h = VISE_ERR_NOT_SUPPORTED, e = VISE_ERR_NOT_SUPPORTED;
    if (!host || !info) return VISE_ERR_INVALID_ARG;
    if (host->abi_major != 1 || host->abi_minor < 4) return VISE_ERR_ABI_MISMATCH;
    if (!HAS(log)) return VISE_ERR_NOT_SUPPORTED;
    if (g_host) return VISE_ERR_ALREADY_REGISTERED;
    info->size = sizeof *info;
    info->abi_major = 1;
    info->abi_minor = 4;
    info->name.data = "clip-report"; info->name.len = 11;
    info->version.data = CR_VERSION; info->version.len = sizeof CR_VERSION - 1;
    info->author.data = "GTA Modding project"; info->author.len = 19;
    g_host = host;
    InitializeCriticalSection(&g_toast_cs);
    InitializeCriticalSection(&g_take_cs);
    InitializeCriticalSection(&g_voice_cs);

    find_paths();
    load_ini();

    g_quit = CreateEventW(NULL, TRUE, FALSE, NULL);
    g_wake = CreateEventW(NULL, FALSE, FALSE, NULL);
    g_place_done = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (HAS(register_tick) && HAS(invoke_native) && host->register_tick(host->ctx, on_tick, NULL, &g_tick_h) != VISE_OK)
        memset(&g_tick_h, 0, sizeof g_tick_h);
    g_thread = CreateThread(NULL, 0, worker, NULL, 0, NULL);
    if (!g_thread) { logf_(VISE_LOG_ERROR, "clip-report: no worker thread"); g_host = NULL; return VISE_ERR_INTERNAL; }

    if (HAS(register_key)) k = host->register_key(host->ctx, on_key, NULL, &g_key_h);
    g_poll_thread = CreateThread(NULL, 0, poll_keys, NULL, 0, NULL);
    if (HAS(register_hud)) h = host->register_hud(host->ctx, on_hud, NULL, &g_hud_h);
    if (HAS(subscribe_event)) {
        vise_str_view_t ev = { "clip_report.take", 16 };
        e = host->subscribe_event(host->ctx, ev, on_take, NULL, &g_sub_take);
    }
    logf_(VISE_LOG_INFO, "clip-report %s: ready; key %s (0x%02X, %s), reports to %ls, CBBE folder %ls, on-screen note %s, event %s, place %s, names %s, spoken lines %s",
          CR_VERSION, g_key_name, g_vk, k == VISE_OK ? "VISE keyboard and read directly" : "read directly", g_out_dir, g_body_dir,
          h == VISE_OK ? "on" : "off", e == VISE_OK ? "on" : "off", vise_handle_valid(g_tick_h) ? "on" : "off",
          GetFileAttributesW(g_names_path) != INVALID_FILE_ATTRIBUTES ? "found" : "NOT FOUND",
          GetFileAttributesW(g_lines_path) != INVALID_FILE_ATTRIBUTES ? "found" : "NOT FOUND");
    return VISE_OK;
}

__declspec(dllexport) void VISE_CALL vise_plugin_shutdown(const vise_host_api_v1 *host)
{
    if (!host || host != g_host) return;
    if (HAS(unregister_key) && vise_handle_valid(g_key_h)) host->unregister_key(host->ctx, g_key_h);
    if (HAS(unregister_hud) && vise_handle_valid(g_hud_h)) host->unregister_hud(host->ctx, g_hud_h);
    if (HAS(unsubscribe_event) && vise_handle_valid(g_sub_take)) host->unsubscribe_event(host->ctx, g_sub_take);
    SetEvent(g_quit);
    if (g_thread) { WaitForSingleObject(g_thread, 8000); CloseHandle(g_thread); g_thread = NULL; }
    if (g_poll_thread) { WaitForSingleObject(g_poll_thread, 1000); CloseHandle(g_poll_thread); g_poll_thread = NULL; }
    if (HAS(unregister_tick) && vise_handle_valid(g_tick_h)) host->unregister_tick(host->ctx, g_tick_h);
    memset(&g_tick_h, 0, sizeof g_tick_h);
    CloseHandle(g_quit); CloseHandle(g_wake); CloseHandle(g_place_done);
    free(g_names); g_names = NULL; g_names_len = 0;
    free(g_lines); g_lines = NULL;
    g_host = NULL;
}
