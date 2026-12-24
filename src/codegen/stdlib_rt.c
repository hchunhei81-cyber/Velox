/* Velox 2.2 Standard Library Runtime (10 modules x 10 functions) */
#include <ctype.h>
#include <unistd.h>
#include <regex.h>
#include <sys/time.h>

static __attribute__((unused)) velox_str vx_str_dup_n(const char *s, size_t n) {
    char *b = (char *)malloc(n + 1);
    if (!b) return "";
    if (s && n > 0) memcpy(b, s, n);
    b[n] = '\0';
    return b;
}

/* === std.str === */
static __attribute__((unused)) velox_str vx_str_trim_start(velox_str s) {
    if (!s) return "";
    while (*s && isspace((unsigned char)*s)) s++;
    return vx_str_dup_n(s, strlen(s));
}
static __attribute__((unused)) velox_str vx_str_trim_end(velox_str s) {
    if (!s) return "";
    size_t n = strlen(s);
    while (n > 0 && isspace((unsigned char)s[n - 1])) n--;
    return vx_str_dup_n(s, n);
}
static __attribute__((unused)) velox_str vx_str_upper(velox_str s) {
    if (!s) return "";
    size_t n = strlen(s);
    char *b = (char *)malloc(n + 1);
    if (!b) return "";
    for (size_t i = 0; i < n; i++) b[i] = (char)toupper((unsigned char)s[i]);
    b[n] = '\0';
    return b;
}
static __attribute__((unused)) velox_str vx_str_lower(velox_str s) {
    if (!s) return "";
    size_t n = strlen(s);
    char *b = (char *)malloc(n + 1);
    if (!b) return "";
    for (size_t i = 0; i < n; i++) b[i] = (char)tolower((unsigned char)s[i]);
    b[n] = '\0';
    return b;
}
static __attribute__((unused)) bool vx_str_starts_with(velox_str s, velox_str p) {
    if (!s || !p) return false;
    size_t pl = strlen(p);
    return strncmp(s, p, pl) == 0;
}
static __attribute__((unused)) bool vx_str_ends_with(velox_str s, velox_str suf) {
    if (!s || !suf) return false;
    size_t sl = strlen(s), xl = strlen(suf);
    return xl <= sl && strcmp(s + (sl - xl), suf) == 0;
}
static __attribute__((unused)) bool vx_str_contains(velox_str s, velox_str sub) {
    if (!s || !sub) return false;
    return strstr(s, sub) != NULL;
}
static __attribute__((unused)) velox_str vx_str_replace(velox_str s, velox_str from, velox_str to) {
    if (!s) return "";
    if (!from || !*from) return vx_str_dup_n(s, strlen(s));
    if (!to) to = "";
    size_t fl = strlen(from), tl = strlen(to);
    size_t cnt = 0;
    const char *p = s;
    while ((p = strstr(p, from)) != NULL) { cnt++; p += fl; }
    size_t sl = strlen(s);
    size_t out_n = sl + cnt * (tl >= fl ? (tl - fl) : 0);
    if (tl < fl && cnt > 0) out_n = sl - cnt * (fl - tl);
    char *b = (char *)malloc(out_n + 1);
    if (!b) return "";
    char *dst = b;
    p = s;
    const char *hit;
    while ((hit = strstr(p, from)) != NULL) {
        size_t chunk = (size_t)(hit - p);
        memcpy(dst, p, chunk); dst += chunk;
        memcpy(dst, to, tl); dst += tl;
        p = hit + fl;
    }
    size_t rem = strlen(p);
    memcpy(dst, p, rem); dst[rem] = '\0';
    return b;
}
static __attribute__((unused)) velox_str vx_str_repeat(velox_str s, int64_t n) {
    if (!s || n <= 0) return "";
    size_t sl = strlen(s);
    if (sl == 0) return "";
    if (n > 100000) n = 100000;
    char *b = (char *)malloc(sl * (size_t)n + 1);
    if (!b) return "";
    for (int64_t i = 0; i < n; i++) memcpy(b + (size_t)i * sl, s, sl);
    b[sl * (size_t)n] = '\0';
    return b;
}

/* === std.path === */
static __attribute__((unused)) velox_str vx_path_dirname(velox_str p) {
    if (!p || !*p) return ".";
    const char *sl = strrchr(p, '/');
    if (!sl) return ".";
    if (sl == p) return "/";
    return vx_str_dup_n(p, (size_t)(sl - p));
}
static __attribute__((unused)) velox_str vx_path_ext(velox_str p) {
    if (!p) return "";
    const char *base = strrchr(p, '/');
    base = base ? base + 1 : p;
    const char *dot = strrchr(base, '.');
    if (!dot || dot == base) return "";
    return vx_str_dup_n(dot + 1, strlen(dot + 1));
}
static __attribute__((unused)) velox_str vx_path_stem(velox_str p) {
    if (!p) return "";
    const char *base = strrchr(p, '/');
    base = base ? base + 1 : p;
    const char *dot = strrchr(base, '.');
    if (!dot || dot == base) return vx_str_dup_n(base, strlen(base));
    return vx_str_dup_n(base, (size_t)(dot - base));
}
static __attribute__((unused)) velox_str vx_path_join(velox_str a, velox_str b) {
    if (!a || !*a) return b ? vx_str_dup_n(b, strlen(b)) : "";
    if (!b || !*b) return vx_str_dup_n(a, strlen(a));
    if (b[0] == '/') return vx_str_dup_n(b, strlen(b));
    size_t al = strlen(a), bl = strlen(b);
    bool slash = a[al - 1] == '/';
    char *r = (char *)malloc(al + bl + (slash ? 1 : 2));
    if (!r) return "";
    memcpy(r, a, al);
    size_t off = al;
    if (!slash) r[off++] = '/';
    memcpy(r + off, b, bl);
    r[off + bl] = '\0';
    return r;
}
static __attribute__((unused)) bool vx_path_is_abs(velox_str p) { return p && p[0] == '/'; }
static __attribute__((unused)) bool vx_path_is_rel(velox_str p) { return !p || p[0] != '/'; }
static __attribute__((unused)) bool vx_path_has_ext(velox_str p, velox_str ext) {
    if (!p || !ext) return false;
    if (ext[0] == '.') ext++;
    const char *base = strrchr(p, '/');
    base = base ? base + 1 : p;
    const char *dot = strrchr(base, '.');
    if (!dot || dot == base) return *ext == '\0';
    return strcmp(dot + 1, ext) == 0;
}
static __attribute__((unused)) velox_str vx_path_normalize(velox_str p) {
    if (!p || !*p) return ".";
    size_t n = strlen(p);
    char *r = (char *)malloc(n + 1);
    if (!r) return "";
    size_t o = 0;
    for (size_t i = 0; i < n; i++) {
        if (p[i] == '/' && o > 0 && r[o - 1] == '/') continue;
        if (p[i] == '.' && i + 1 < n && p[i + 1] == '/' && (o == 0 || r[o - 1] == '/')) {
            i++;
            continue;
        }
        r[o++] = p[i];
    }
    while (o > 1 && r[o - 1] == '/') o--;
    r[o] = '\0';
    return r;
}
static __attribute__((unused)) velox_str vx_path_with_ext(velox_str p, velox_str ext) {
    if (!p) return "";
    if (!ext) ext = "";
    if (ext[0] == '.') ext++;
    velox_str dir = vx_path_dirname(p);
    velox_str stem = vx_path_stem(p);
    size_t sl = strlen(stem), el = strlen(ext);
    char *fname = (char *)malloc(sl + el + 2);
    if (!fname) return "";
    if (el > 0) snprintf(fname, sl + el + 2, "%s.%s", stem, ext);
    else snprintf(fname, sl + el + 2, "%s", stem);
    if (strcmp(dir, ".") == 0 && !strchr(p, '/')) return fname;
    return vx_path_join(dir, fname);
}

/* === std.base64 === */
static __attribute__((unused)) int vx_b64_val(unsigned char c) {
    if (c >= 'A' && c <= 'Z') return c - 'A';
    if (c >= 'a' && c <= 'z') return c - 'a' + 26;
    if (c >= '0' && c <= '9') return c - '0' + 52;
    if (c == '+' || c == '-') return 62;
    if (c == '/' || c == '_') return 63;
    return -1;
}
static __attribute__((unused)) velox_str vx_b64_enc_tbl(velox_str s, const char *tbl, bool pad) {
    if (!s) return "";
    size_t bl = strlen(s);
    size_t ol = ((bl + 2) / 3) * 4;
    char *bo = (char *)malloc(ol + 1);
    if (!bo) return "";
    size_t bi = 0, bj = 0;
    while (bi < bl) {
        uint32_t o = (uint32_t)(unsigned char)s[bi++] << 16;
        if (bi < bl) o |= (uint32_t)(unsigned char)s[bi++] << 8;
        if (bi < bl) o |= (uint32_t)(unsigned char)s[bi++];
        bo[bj++] = tbl[(o >> 18) & 63];
        bo[bj++] = tbl[(o >> 12) & 63];
        bo[bj++] = tbl[(o >> 6) & 63];
        bo[bj++] = tbl[o & 63];
    }
    if (bl % 3 == 1) { if (pad) { bo[ol - 1] = '='; bo[ol - 2] = '='; } else ol -= 2; }
    else if (bl % 3 == 2) { if (pad) bo[ol - 1] = '='; else ol -= 1; }
    bo[ol] = '\0';
    return bo;
}
static __attribute__((unused)) velox_str vx_base64_decode(velox_str s) {
    if (!s) return "";
    size_t n = strlen(s);
    char *out = (char *)malloc(n + 1);
    if (!out) return "";
    size_t o = 0;
    int buf = 0, bits = 0;
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == '=' || isspace(c)) continue;
        int v = vx_b64_val(c);
        if (v < 0) break;
        buf = (buf << 6) | v;
        bits += 6;
        if (bits >= 8) { bits -= 8; out[o++] = (char)((buf >> bits) & 0xFF); }
    }
    out[o] = '\0';
    return out;
}
static __attribute__((unused)) velox_str vx_base64_url_encode(velox_str s) {
    return vx_b64_enc_tbl(s, "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_", false);
}
static __attribute__((unused)) velox_str vx_base64_url_decode(velox_str s) { return vx_base64_decode(s); }
static __attribute__((unused)) velox_str vx_base64_encode_nopad(velox_str s) {
    return vx_b64_enc_tbl(s, "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/", false);
}
static __attribute__((unused)) bool vx_base64_is_valid(velox_str s) {
    if (!s) return false;
    size_t n = strlen(s);
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == '=' || isspace(c)) continue;
        if (vx_b64_val(c) < 0) return false;
    }
    return true;
}
static __attribute__((unused)) int64_t vx_base64_encoded_len(int64_t n) { return n <= 0 ? 0 : ((n + 2) / 3) * 4; }
static __attribute__((unused)) int64_t vx_base64_decoded_len(velox_str s) {
    if (!s || !*s) return 0;
    size_t n = strlen(s);
    int64_t o = 0;
    int bits = 0;
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == '=' || isspace(c)) continue;
        if (vx_b64_val(c) < 0) break;
        bits += 6;
        if (bits >= 8) { bits -= 8; o++; }
    }
    return o;
}
static __attribute__((unused)) velox_str vx_hex_encode(velox_str s) {
    if (!s) return "";
    static const char hx[] = "0123456789abcdef";
    size_t n = strlen(s);
    char *b = (char *)malloc(n * 2 + 1);
    if (!b) return "";
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        b[i * 2] = hx[c >> 4];
        b[i * 2 + 1] = hx[c & 15];
    }
    b[n * 2] = '\0';
    return b;
}
static __attribute__((unused)) int vx_hx_val(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}
static __attribute__((unused)) velox_str vx_hex_decode(velox_str s) {
    if (!s) return "";
    size_t n = strlen(s);
    char *b = (char *)malloc(n / 2 + 1);
    if (!b) return "";
    size_t o = 0;
    for (size_t i = 0; i + 1 < n; i += 2) {
        int hi = vx_hx_val(s[i]), lo = vx_hx_val(s[i + 1]);
        if (hi < 0 || lo < 0) break;
        b[o++] = (char)((hi << 4) | lo);
    }
    b[o] = '\0';
    return b;
}

/* === std.net === */
static __attribute__((unused)) velox_str vx_url_decode(velox_str s) {
    if (!s) return "";
    size_t n = strlen(s);
    char *b = (char *)malloc(n + 1);
    if (!b) return "";
    size_t o = 0;
    for (size_t i = 0; i < n; i++) {
        if (s[i] == '%' && i + 2 < n) {
            int hi = vx_hx_val(s[i + 1]), lo = vx_hx_val(s[i + 2]);
            if (hi >= 0 && lo >= 0) { b[o++] = (char)((hi << 4) | lo); i += 2; continue; }
        }
        b[o++] = s[i] == '+' ? ' ' : s[i];
    }
    b[o] = '\0';
    return b;
}
static __attribute__((unused)) velox_str vx_url_scheme(velox_str u) {
    if (!u) return "";
    const char *p = strstr(u, "://");
    return p ? vx_str_dup_n(u, (size_t)(p - u)) : "";
}
static __attribute__((unused)) velox_str vx_url_host(velox_str u) {
    if (!u) return "";
    const char *p = strstr(u, "://");
    p = p ? p + 3 : u;
    if (*p == '[') {
        const char *end = strchr(p, ']');
        if (end) return vx_str_dup_n(p, (size_t)(end - p + 1));
    }
    const char *end = p;
    while (*end && *end != '/' && *end != '?' && *end != '#' && *end != ':') end++;
    return vx_str_dup_n(p, (size_t)(end - p));
}
static __attribute__((unused)) int64_t vx_url_port(velox_str u) {
    if (!u) return 0;
    const char *p = strstr(u, "://");
    bool is_https = p && (size_t)(p - u) == 5 && strncmp(u, "https", 5) == 0;
    p = p ? p + 3 : u;
    if (*p == '[') {
        while (*p && *p != ']' && *p != '/' && *p != '?' && *p != '#') p++;
        if (*p == ']') p++;
    } else {
        while (*p && *p != '/' && *p != '?' && *p != '#' && *p != ':') p++;
    }
    if (*p == ':') return strtoll(p + 1, NULL, 10);
    return is_https ? 443 : 80;
}
static __attribute__((unused)) velox_str vx_url_path(velox_str u) {
    if (!u) return "/";
    const char *p = strstr(u, "://");
    p = p ? p + 3 : u;
    const char *sl = strchr(p, '/');
    if (!sl) return "/";
    const char *end = sl;
    while (*end && *end != '?' && *end != '#') end++;
    return vx_str_dup_n(sl, (size_t)(end - sl));
}
static __attribute__((unused)) velox_str vx_url_query(velox_str u) {
    if (!u) return "";
    const char *q = strchr(u, '?');
    if (!q) return "";
    q++;
    const char *end = strchr(q, '#');
    return vx_str_dup_n(q, end ? (size_t)(end - q) : strlen(q));
}
static __attribute__((unused)) bool vx_url_is_http(velox_str u) { return vx_str_starts_with(u, "http://"); }
static __attribute__((unused)) bool vx_url_is_https(velox_str u) { return vx_str_starts_with(u, "https://"); }
static __attribute__((unused)) bool vx_net_is_ipv4(velox_str s) {
    if (!s) return false;
    int parts = 0;
    const char *p = s;
    while (*p) {
        if (!isdigit((unsigned char)*p)) return false;
        int val = 0, digits = 0;
        while (isdigit((unsigned char)*p)) { val = val * 10 + (*p++ - '0'); if (++digits > 3) return false; }
        if (val > 255) return false;
        parts++;
        if (*p == '.') { p++; if (!*p) return false; }
        else if (*p) return false;
    }
    return parts == 4;
}

/* === std.time === */
static __attribute__((unused)) int64_t vx_time_unix_sec(void) { return (int64_t)time(NULL); }
static __attribute__((unused)) int64_t vx_time_unix_ns(void) { struct timespec ts; clock_gettime(CLOCK_REALTIME, &ts); return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec; }
static __attribute__((unused)) int64_t vx_time_mono_ms(void) { return (int64_t)velox_now_ms(); }
static __attribute__((unused)) int64_t vx_time_mono_ns(void) { struct timespec ts; clock_gettime(CLOCK_MONOTONIC, &ts); return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec; }
static __attribute__((unused)) void vx_time_sleep_ms(int64_t ms) {
    if (ms <= 0) return;
    struct timespec ts; ts.tv_sec = ms / 1000; ts.tv_nsec = (ms % 1000) * 1000000L;
    nanosleep(&ts, NULL);
}
static __attribute__((unused)) bool vx_time_is_leap_year(int64_t y) { return (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0); }
static __attribute__((unused)) int64_t vx_time_days_in_month(int64_t y, int64_t m) {
    static const int d[] = {0,31,28,31,30,31,30,31,31,30,31,30,31};
    if (m < 1 || m > 12) return 0;
    if (m == 2 && vx_time_is_leap_year(y)) return 29;
    return d[m];
}
static __attribute__((unused)) int64_t vx_time_elapsed_ms(int64_t start_ms) { return (int64_t)velox_now_ms() - start_ms; }
static __attribute__((unused)) int64_t vx_time_current_year(void) { time_t t = time(NULL); struct tm _tm; gmtime_r(&t, &_tm); return (int64_t)(_tm.tm_year + 1900); }

/* === std.env === */
static __attribute__((unused)) velox_str vx_env_get_or(velox_str k, velox_str d) { const char *v = k ? getenv(k) : NULL; return v ? v : (d ? d : ""); }
static __attribute__((unused)) bool vx_env_has(velox_str k) { return k && getenv(k) != NULL; }
static __attribute__((unused)) bool vx_env_set(velox_str k, velox_str v) { return k && v && setenv(k, v, 1) == 0; }
static __attribute__((unused)) bool vx_env_unset(velox_str k) { return k && unsetenv(k) == 0; }
static __attribute__((unused)) velox_str vx_env_home(void) { const char *v = getenv("HOME"); return v ? v : ""; }
static __attribute__((unused)) velox_str vx_env_tmp_dir(void) { const char *v = getenv("TMPDIR"); return v ? v : "/tmp"; }
static __attribute__((unused)) velox_str vx_env_user(void) { const char *v = getenv("USER"); return v ? v : ""; }
static __attribute__((unused)) velox_str vx_env_path(void) { const char *v = getenv("PATH"); return v ? v : ""; }
static __attribute__((unused)) bool vx_env_is_set_nonempty(velox_str k) { const char *v = k ? getenv(k) : NULL; return v && *v; }

/* === std.os === */
static __attribute__((unused)) velox_str vx_os_arch(void) {
#if defined(__aarch64__) || defined(_M_ARM64)
    return "arm64";
#elif defined(__x86_64__) || defined(_M_X64)
    return "x86_64";
#else
    return "unknown";
#endif
}
static __attribute__((unused)) int64_t vx_os_pid(void) { return (int64_t)getpid(); }
static __attribute__((unused)) int64_t vx_os_ppid(void) { return (int64_t)getppid(); }
static __attribute__((unused)) int64_t vx_os_uid(void) { return (int64_t)getuid(); }
static __attribute__((unused)) int64_t vx_os_gid(void) { return (int64_t)getgid(); }
static __attribute__((unused)) velox_str vx_os_cwd(void) { char *b = (char *)malloc(1024); if (!b) return ""; if (!getcwd(b, 1024)) { free(b); return ""; } return b; }
static __attribute__((unused)) velox_str vx_os_hostname(void) { char *b = (char *)malloc(256); if (!b) return ""; if (gethostname(b, 255) != 0) { free(b); return ""; } b[255] = '\0'; return b; }
static __attribute__((unused)) int64_t vx_os_cpu_count(void) { long c = sysconf(_SC_NPROCESSORS_ONLN); return c > 0 ? (int64_t)c : 1; }
static __attribute__((unused)) bool vx_os_is_unix(void) {
#ifdef _WIN32
    return false;
#else
    return true;
#endif
}

/* === std.crypto === */
static __attribute__((unused)) uint64_t vx_fnv1a_u64(velox_str s) {
    uint64_t h = 14695981039346656037ULL;
    if (s) while (*s) { h ^= (uint64_t)(unsigned char)(*s++); h *= 1099511628211ULL; }
    return h;
}
static __attribute__((unused)) velox_str vx_hash_fnv1a_hex(velox_str s) {
    char *b = (char *)malloc(17); if (!b) return "";
    snprintf(b, 17, "%016llx", (unsigned long long)vx_fnv1a_u64(s));
    return b;
}
static __attribute__((unused)) int64_t vx_hash_djb2(velox_str s) {
    uint64_t h = 5381ULL;
    if (s) while (*s) h = ((h << 5) + h) + (uint64_t)(unsigned char)(*s++);
    return (int64_t)h;
}
static __attribute__((unused)) int64_t vx_hash_sdbm(velox_str s) {
    uint64_t h = 0;
    if (s) while (*s) { h = (uint64_t)(unsigned char)(*s++) + (h << 6) + (h << 16) - h; }
    return (int64_t)h;
}
static __attribute__((unused)) int64_t vx_hash_crc32(velox_str s) {
    uint32_t crc = 0xFFFFFFFFu;
    if (s) while (*s) {
        crc ^= (uint8_t)(*s++);
        for (int i = 0; i < 8; i++) crc = (crc >> 1) ^ (0xEDB88320u & (uint32_t)-(int32_t)(crc & 1u));
    }
    return (int64_t)(~crc);
}
static __attribute__((unused)) velox_str vx_hash_crc32_hex(velox_str s) {
    char *b = (char *)malloc(9); if (!b) return "";
    snprintf(b, 9, "%08x", (unsigned int)vx_hash_crc32(s));
    return b;
}
static __attribute__((unused)) bool vx_crypto_const_eq(velox_str a, velox_str b) {
    if (!a || !b) return a == b;
    size_t la = strlen(a), lb = strlen(b);
    unsigned char diff = (unsigned char)(la != lb);
    size_t n = la < lb ? la : lb;
    for (size_t i = 0; i < n; i++) diff |= (unsigned char)(a[i] ^ b[i]);
    return diff == 0;
}
static __attribute__((unused)) velox_str vx_crypto_xor(velox_str s, int64_t key) {
    if (!s) return "";
    size_t n = strlen(s);
    char *b = (char *)malloc(n + 1); if (!b) return "";
    unsigned char k = (unsigned char)(key & 0xFF);
    for (size_t i = 0; i < n; i++) b[i] = (char)((unsigned char)s[i] ^ k);
    b[n] = '\0';
    return b;
}
static __attribute__((unused)) bool vx_crypto_is_hex(velox_str s) {
    if (!s || !*s) return false;
    while (*s) { if (vx_hx_val(*s++) < 0) return false; }
    return true;
}
static __attribute__((unused)) int64_t vx_crypto_rand_u64(void) {
    uint64_t x = 0;
#if defined(__APPLE__) || defined(__FreeBSD__) || defined(__OpenBSD__) || defined(__NetBSD__)
    arc4random_buf(&x, sizeof(x));
#else
    static _Atomic uint64_t seed = 0;
    x = (uint64_t)time(NULL) ^ (atomic_fetch_add(&seed, 1ULL) * 0x9E3779B97F4A7C15ULL) ^ (uint64_t)clock();
    x ^= x >> 12; x ^= x << 25; x ^= x >> 27;
    x *= 2685821657736338717ULL;
#endif
    return (int64_t)x;
}

/* === std.regex === */
static __attribute__((unused)) bool vx_regex_match_icase(velox_str pat, velox_str txt) {
    if (!pat || !txt) return false;
    regex_t re; if (regcomp(&re, pat, REG_EXTENDED | REG_ICASE | REG_NOSUB) != 0) return false;
    int r = regexec(&re, txt, 0, NULL, 0); regfree(&re); return r == 0;
}
static __attribute__((unused)) bool vx_regex_is_valid(velox_str pat) {
    if (!pat) return false;
    regex_t re; if (regcomp(&re, pat, REG_EXTENDED | REG_NOSUB) != 0) return false;
    regfree(&re); return true;
}
static __attribute__((unused)) int64_t vx_regex_find_pos(velox_str pat, velox_str txt) {
    if (!pat || !txt) return -1;
    regex_t re; if (regcomp(&re, pat, REG_EXTENDED) != 0) return -1;
    regmatch_t m; int r = regexec(&re, txt, 1, &m, 0); regfree(&re);
    return r == 0 ? (int64_t)m.rm_so : -1;
}
static __attribute__((unused)) int64_t vx_regex_find_end(velox_str pat, velox_str txt) {
    if (!pat || !txt) return -1;
    regex_t re; if (regcomp(&re, pat, REG_EXTENDED) != 0) return -1;
    regmatch_t m; int r = regexec(&re, txt, 1, &m, 0); regfree(&re);
    return r == 0 ? (int64_t)m.rm_eo : -1;
}
static __attribute__((unused)) int64_t vx_regex_count(velox_str pat, velox_str txt) {
    if (!pat || !txt) return 0;
    regex_t re; if (regcomp(&re, pat, REG_EXTENDED) != 0) return 0;
    int64_t cnt = 0; const char *p = txt; regmatch_t m;
    while (*p && regexec(&re, p, 1, &m, 0) == 0) {
        cnt++;
        if (m.rm_eo <= 0) p++;
        else p += m.rm_eo;
    }
    regfree(&re); return cnt;
}
static __attribute__((unused)) bool vx_regex_is_email(velox_str s) { return velox_regex_match("^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\\.[A-Za-z]{2,}$", s); }
static __attribute__((unused)) bool vx_regex_is_digits(velox_str s) { return velox_regex_match("^[0-9]+$", s); }
static __attribute__((unused)) bool vx_regex_is_alpha(velox_str s) { return velox_regex_match("^[A-Za-z]+$", s); }
static __attribute__((unused)) bool vx_regex_is_alnum(velox_str s) { return velox_regex_match("^[A-Za-z0-9]+$", s); }

/* === std.uuid === */
static __attribute__((unused)) velox_str vx_uuid_nil(void) { return "00000000-0000-0000-0000-000000000000"; }
static __attribute__((unused)) velox_str vx_uuid_max(void) { return "ffffffff-ffff-ffff-ffff-ffffffffffff"; }
static __attribute__((unused)) bool vx_uuid_is_valid(velox_str s) {
    return velox_regex_match("^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$", s);
}
static __attribute__((unused)) bool vx_uuid_is_nil(velox_str s) { return s && strcmp(s, "00000000-0000-0000-0000-000000000000") == 0; }
static __attribute__((unused)) int64_t vx_uuid_version(velox_str s) {
    if (!vx_uuid_is_valid(s)) return -1;
    int v = vx_hx_val(s[14]); return v >= 0 ? (int64_t)v : -1;
}
static __attribute__((unused)) int64_t vx_uuid_variant(velox_str s) {
    if (!vx_uuid_is_valid(s)) return -1;
    int v = vx_hx_val(s[19]); if (v < 0) return -1;
    if ((v & 0x8) == 0) return 0;
    if ((v & 0xC) == 0x8) return 1;
    if ((v & 0xE) == 0xC) return 2;
    return 3;
}
static __attribute__((unused)) velox_str vx_uuid_compact(velox_str s) { return vx_str_replace(s, "-", ""); }
static __attribute__((unused)) velox_str vx_uuid_upper(velox_str s) { return vx_str_upper(s); }
static __attribute__((unused)) velox_str vx_uuid_lower(velox_str s) { return vx_str_lower(s); }
