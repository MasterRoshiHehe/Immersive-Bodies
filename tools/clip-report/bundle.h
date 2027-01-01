/* ---------- the one file a tester sends ---------- */
/* <reports>\send-me\bug-report-<name>.zip: the picture, the report, the ends of the mods' logs and their settings.
 * Paths, the Windows user name and the computer name are taken out of every text. No game files, no memory dumps. */
typedef struct { char name[48]; char *data; size_t n; unsigned crc; unsigned at; } zfile;
typedef struct { zfile f[24]; int n; } zlist;

static unsigned crc32_of(const char *p, size_t n)
{
    unsigned c = 0xFFFFFFFFu;
    size_t i;
    int k;
    for (i = 0; i < n; i++) {
        c ^= (unsigned char)p[i];
        for (k = 0; k < 8; k++) c = (c >> 1) ^ (0xEDB88320u & (0u - (c & 1u)));
    }
    return ~c;
}

static int is_sep(char c) { return c == '\\' || c == '/'; }
static int path_end(char c) { return !c || c == '\n' || c == '\r' || c == '\t' || c == '"' || c == '\'' || c == '|' || c == ';' || c == ',' || c == '<' || c == '>'; }
static int word_char(char c) { return isalnum((unsigned char)c) || c == '_' || (c & 0x80); }

/* "X:\a\b\c.txt", "\\server\share\c.txt", "C:/Users/x" -> "<path>\c.txt" */
static void scrub_paths(const char *s, text *out)
{
    const char *p = s, *from = s;
    while (*p) {
        int drive = isalpha((unsigned char)p[0]) && p[1] == ':' && is_sep(p[2]) && (p == s || !isalpha((unsigned char)p[-1]));
        int unc = p[0] == '\\' && p[1] == '\\' && (isalnum((unsigned char)p[2]) || p[2] == '?' || (p[2] == '\\' && p[3] == '\\'));
        const char *e, *last, *q;
        if (!drive && !unc) { p++; continue; }
        for (e = p + 2; !path_end(*e); e++) {}
        for (last = q = p + 2; q < e; q++) if (is_sep(*q)) last = q + 1;
        put(out, "%.*s<path>/", (int)(p - from), from);
        from = last; p = e;
    }
    put(out, "%s", from);
}

static void scrub_word(text *t, const char *word, const char *instead)
{
    text out = { 0 };
    size_t n = strlen(word);
    const char *p, *from;
    if (n < 3 || !t->s) return;
    for (p = from = t->s; *p; ) {
        if (!_strnicmp(p, word, n) && (p == t->s || !word_char(p[-1])) && !word_char(p[n])) {
            put(&out, "%.*s%s", (int)(p - from), from, instead);
            p += n; from = p;
        } else p++;
    }
    put(&out, "%s", from);
    free(t->s);
    *t = out;
}

static void zadd(zlist *z, const char *name, char *data, size_t n)
{
    zfile *f;
    if (!data || z->n >= (int)(sizeof z->f / sizeof z->f[0])) { free(data); return; }
    f = &z->f[z->n++];
    snprintf(f->name, sizeof f->name, "%s", name);
    f->data = data; f->n = n;
}

static void zadd_text(zlist *z, const char *name, const char *s)
{
    text out = { 0 };
    wchar_t w[256];
    char who[256];
    DWORD n;
    scrub_paths(s, &out);
    n = 256;
    if (GetUserNameW(w, &n) && WideCharToMultiByte(CP_UTF8, 0, w, -1, who, sizeof who, NULL, NULL)) scrub_word(&out, who, "<user>");
    n = 256;
    if (GetComputerNameW(w, &n) && WideCharToMultiByte(CP_UTF8, 0, w, -1, who, sizeof who, NULL, NULL)) scrub_word(&out, who, "<pc>");
    if (out.s) zadd(z, name, out.s, out.n);
}

/* The last `most` bytes of a file, from the start of a line. NULL when there is none. */
static char *read_end(const wchar_t *path, size_t most)
{
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    LARGE_INTEGER size, pos;
    char *b = NULL;
    DWORD got = 0;
    size_t n;
    if (f == INVALID_HANDLE_VALUE) return NULL;
    if (GetFileSizeEx(f, &size)) {
        n = size.QuadPart > (LONGLONG)most ? most : (size_t)size.QuadPart;
        pos.QuadPart = size.QuadPart - (LONGLONG)n;
        b = (char *)malloc(n + 1);
        if (b && SetFilePointerEx(f, pos, NULL, FILE_BEGIN) && ReadFile(f, b, (DWORD)n, &got, NULL)) {
            b[got] = 0;
            if (pos.QuadPart) {
                char *nl = strchr(b, '\n');
                if (nl) memmove(b, nl + 1, strlen(nl + 1) + 1);
            }
        } else { free(b); b = NULL; }
    }
    CloseHandle(f);
    return b;
}

static void under_root(wchar_t *out, const wchar_t *rest)
{
    _snwprintf(out, MAX_PATH, L"%ls\\%ls", g_root, rest);
    out[MAX_PATH - 1] = 0;
}

static void add_file(zlist *z, const char *name, const wchar_t *rest, size_t most)
{
    wchar_t path[MAX_PATH];
    char *b;
    under_root(path, rest);
    b = read_end(path, most);
    if (b) zadd_text(z, name, b);
    free(b);
}

/* vise.log: the start (versions, which mods loaded), our mods' lines, warnings and errors. Other mods' chatter stays out. */
static void add_vise_log(zlist *z)
{
    static const char *KEEP[] = { "vi_body", "vi-body", "ogc-cloth", "ogc_cloth", "clip-report", "racemenu", "outfit_menu",
                                  "keep_outfit", "version=", "loaded plugin", "loaded plain ASI", "[ERROR]", "[WARN]", "perf hitch" };
    char *b = read_end(g_log_path, 16 * 1024 * 1024), *line, *next;
    text t = { 0 };
    size_t i;
    if (!b) return;
    for (line = b; line && *line; line = next) {
        next = strchr(line, '\n');
        if (next) *next++ = 0;
        for (i = 0; i < sizeof KEEP / sizeof KEEP[0]; i++)
            if (strstr(line, KEEP[i])) { put(&t, "%s\n", line); break; }
    }
    if (t.s) zadd_text(z, "vise-log.txt", t.n > 400000 ? t.s + t.n - 400000 : t.s);
    free(t.s);
    free(b);
}

/* ogc-cloth writes what it saw of the worn pieces on the same press, on a thread of its own: its last part of marks.log. */
static void add_cloth_mark(zlist *z, FILETIME pressed)
{
    wchar_t path[MAX_PATH], asi[MAX_PATH];
    WIN32_FILE_ATTRIBUTE_DATA a;
    ULARGE_INTEGER p, w;
    char *b, *last = NULL, *q;
    int i;
    under_root(asi, L"plugins\\ogc-cloth.asi");
    under_root(path, L"plugins\\ogc-cloth\\marks\\marks.log");
    if (GetFileAttributesW(asi) == INVALID_FILE_ATTRIBUTES) return;
    p.LowPart = pressed.dwLowDateTime; p.HighPart = pressed.dwHighDateTime;
    for (i = 0; ; i++) {
        if (GetFileAttributesExW(path, GetFileExInfoStandard, &a)) {
            w.LowPart = a.ftLastWriteTime.dwLowDateTime; w.HighPart = a.ftLastWriteTime.dwHighDateTime;
            if (w.QuadPart + 20000000ull >= p.QuadPart) break; /* written for this press (2 s of slack) */
        }
        if (i >= 30) return; /* none for this press: an old one would mislead */
        Sleep(100);
    }
    Sleep(200);
    b = read_end(path, 1024 * 1024);
    if (!b) return;
    for (q = b; (q = strstr(q, "Z outfit ")) != NULL; q++) last = q;
    if (last) {
        while (last > b && last[-1] != '\n') last--;
        zadd_text(z, "ogc-cloth-mark.txt", last);
    }
    free(b);
}

/* Which builds the tester runs: size and CRC32 of the mods' own files. */
static void add_versions(zlist *z)
{
    static const wchar_t *FILES[] = { L"vise_core.dll", L"plugins\\vi_body.asi", L"plugins\\ogc-cloth.asi", L"plugins\\clip-report.asi",
                                      L"plugins\\racemenu.asi" };
    text t = { 0 };
    size_t i;
    put(&t, "clip-report %s\n", CR_VERSION);
    for (i = 0; i < sizeof FILES / sizeof FILES[0]; i++) {
        wchar_t path[MAX_PATH];
        FILE *f;
        long n;
        char *b;
        under_root(path, FILES[i]);
        f = _wfopen(path, L"rb");
        if (!f) { put(&t, "%ls: not there\n", FILES[i]); continue; }
        fseek(f, 0, SEEK_END); n = ftell(f); fseek(f, 0, SEEK_SET);
        b = n > 0 && n < 64 * 1024 * 1024 ? (char *)malloc((size_t)n) : NULL;
        if (b && fread(b, 1, (size_t)n, f) == (size_t)n) put(&t, "%ls: %ld bytes, crc32 %08x\n", FILES[i], n, crc32_of(b, (size_t)n));
        free(b);
        fclose(f);
    }
    if (t.s) zadd(z, "versions.txt", t.s, t.n);
}

static void le(FILE *f, unsigned v, int bytes) { while (bytes--) { fputc((int)(v & 0xFF), f); v >>= 8; } }

/* A zip without compression. */
static int zwrite(const wchar_t *path, zlist *z, const SYSTEMTIME *t)
{
    unsigned date = (unsigned)(((t->wYear - 1980) << 9) | (t->wMonth << 5) | t->wDay);
    unsigned tim = (unsigned)((t->wHour << 11) | (t->wMinute << 5) | (t->wSecond / 2));
    wchar_t tmp[MAX_PATH + 8];
    FILE *f;
    long dir, end;
    int i, ok;
    _snwprintf(tmp, MAX_PATH + 8, L"%ls.tmp", path);
    tmp[MAX_PATH + 7] = 0;
    f = _wfopen(tmp, L"wb");
    if (!f) return 0;
    for (i = 0; i < z->n; i++) {
        zfile *e = &z->f[i];
        e->at = (unsigned)ftell(f);
        e->crc = crc32_of(e->data, e->n);
        le(f, 0x04034b50, 4); le(f, 20, 2); le(f, 0, 2); le(f, 0, 2); le(f, tim, 2); le(f, date, 2);
        le(f, e->crc, 4); le(f, (unsigned)e->n, 4); le(f, (unsigned)e->n, 4); le(f, (unsigned)strlen(e->name), 2); le(f, 0, 2);
        fputs(e->name, f);
        fwrite(e->data, 1, e->n, f);
    }
    dir = ftell(f);
    for (i = 0; i < z->n; i++) {
        zfile *e = &z->f[i];
        le(f, 0x02014b50, 4); le(f, 20, 2); le(f, 20, 2); le(f, 0, 2); le(f, 0, 2); le(f, tim, 2); le(f, date, 2);
        le(f, e->crc, 4); le(f, (unsigned)e->n, 4); le(f, (unsigned)e->n, 4); le(f, (unsigned)strlen(e->name), 2);
        le(f, 0, 2); le(f, 0, 2); le(f, 0, 2); le(f, 0, 2); le(f, 0, 4); le(f, e->at, 4);
        fputs(e->name, f);
    }
    end = ftell(f);
    le(f, 0x06054b50, 4); le(f, 0, 2); le(f, 0, 2); le(f, (unsigned)z->n, 2); le(f, (unsigned)z->n, 2);
    le(f, (unsigned)(end - dir), 4); le(f, (unsigned)dir, 4); le(f, 0, 2);
    ok = !ferror(f);
    ok = !fclose(f) && ok;
    return ok && MoveFileExW(tmp, path, MOVEFILE_REPLACE_EXISTING);
}

static int send_me(const wchar_t *dir, const char *name, const char *report, const SYSTEMTIME *lt, FILETIME pressed)
{
    zlist z;
    wchar_t path[MAX_PATH];
    char *jpg = NULL;
    size_t jn = 0;
    int i, ok;
    memset(&z, 0, sizeof z);
    _snwprintf(path, MAX_PATH, L"%ls\\shot.jpg", dir);
    path[MAX_PATH - 1] = 0;
    jpg = read_file(path, &jn);
    if (jpg) zadd(&z, "shot.jpg", jpg, jn);
    if (report) zadd_text(&z, "report.json", report); /* holds body.json too */
    add_vise_log(&z);
    add_cloth_mark(&z, pressed);
    add_file(&z, "ogc-cloth-log.txt", L"plugins\\ogc-cloth\\ogc-cloth.log", 300000);
    add_file(&z, "vi-body-log.txt", L"logs\\vi-body.log", 300000);
    add_file(&z, "ogc-cloth.ini", L"plugins\\ogc-cloth\\ogc-cloth.ini", 100000);
    add_file(&z, "ogc-cloth-physics.txt", L"plugins\\ogc-cloth\\physics.txt", 100000);
    add_file(&z, "body-physics.json", L"mods\\body_studio\\physics.json", 100000);
    add_file(&z, "breast_support.json", L"mods\\body_studio\\breast_support.json", 100000);
    add_file(&z, "garment_fixes.json", L"mods\\body_studio\\garment_fixes.json", 100000);
    add_file(&z, "vise.ini", L"vise.ini", 100000);
    add_versions(&z);
    _snwprintf(path, MAX_PATH, L"%ls\\send-me", g_out_dir);
    path[MAX_PATH - 1] = 0;
    ok = make_dirs(path);
    _snwprintf(path, MAX_PATH, L"%ls\\send-me\\bug-report-%hs.zip", g_out_dir, name);
    path[MAX_PATH - 1] = 0;
    ok = ok && zwrite(path, &z, lt);
    for (i = 0; i < z.n; i++) free(z.f[i].data);
    return ok;
}
