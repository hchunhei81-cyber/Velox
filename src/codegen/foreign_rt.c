/* Velox thread-safe, hardened polyglot foreign execution runtime */
#include <spawn.h>
#include <poll.h>
#include <signal.h>
#include <fcntl.h>

extern char **environ;

typedef struct {
    char *data;
    size_t len;
    size_t cap;
} velox_jbuf_t;

static void velox_jbuf_init(velox_jbuf_t *b) {
    b->cap = 128;
    b->len = 0;
    b->data = (char *)malloc(b->cap);
    if (!b->data) velox_panic("out of memory in json serializer");
    b->data[0] = '\0';
}

static void velox_jbuf_reserve(velox_jbuf_t *b, size_t extra) {
    if (b->len + extra + 1 <= b->cap) return;
    while (b->len + extra + 1 > b->cap) b->cap *= 2;
    char *nd = (char *)realloc(b->data, b->cap);
    if (!nd) velox_panic("out of memory in json serializer");
    b->data = nd;
}

static void velox_jbuf_raw(velox_jbuf_t *b, const char *s) {
    size_t n = strlen(s);
    velox_jbuf_reserve(b, n);
    memcpy(b->data + b->len, s, n);
    b->len += n;
    b->data[b->len] = '\0';
}

static void velox_jbuf_ch(velox_jbuf_t *b, char c) {
    velox_jbuf_reserve(b, 1);
    b->data[b->len++] = c;
    b->data[b->len] = '\0';
}

static void velox_jbuf_i64(velox_jbuf_t *b, int64_t v) {
    char tmp[64];
    snprintf(tmp, sizeof(tmp), "%lld", (long long)v);
    velox_jbuf_raw(b, tmp);
}

static void velox_jbuf_f64(velox_jbuf_t *b, double v) {
    if (!isfinite(v)) {
        velox_jbuf_raw(b, "null");
        return;
    }
    char tmp[64];
    snprintf(tmp, sizeof(tmp), "%.17g", v);
    velox_jbuf_raw(b, tmp);
}

static void velox_jbuf_bool(velox_jbuf_t *b, bool v) {
    velox_jbuf_raw(b, v ? "true" : "false");
}

static void velox_jbuf_str(velox_jbuf_t *b, const char *s) {
    if (!s) {
        velox_jbuf_raw(b, "null");
        return;
    }
    velox_jbuf_ch(b, '"');
    for (const unsigned char *p = (const unsigned char *)s; *p; p++) {
        unsigned char c = *p;
        if (c == '"') velox_jbuf_raw(b, "\\\"");
        else if (c == '\\') velox_jbuf_raw(b, "\\\\");
        else if (c == '\b') velox_jbuf_raw(b, "\\b");
        else if (c == '\f') velox_jbuf_raw(b, "\\f");
        else if (c == '\n') velox_jbuf_raw(b, "\\n");
        else if (c == '\r') velox_jbuf_raw(b, "\\r");
        else if (c == '\t') velox_jbuf_raw(b, "\\t");
        else if (c < 0x20) {
            char hex[8];
            snprintf(hex, sizeof(hex), "\\u%04x", (unsigned)c);
            velox_jbuf_raw(b, hex);
        } else {
            velox_jbuf_ch(b, (char)c);
        }
    }
    velox_jbuf_ch(b, '"');
}

/* Minimal strict JSON decoder helpers */
static void velox_j_ws(const char **p) {
    while (**p == ' ' || **p == '\t' || **p == '\n' || **p == '\r') (*p)++;
}

static bool velox_j_expect(const char **p, char ch) {
    velox_j_ws(p);
    if (**p != ch) return false;
    (*p)++;
    return true;
}

static bool velox_j_parse_i64(const char **p, int64_t *out) {
    velox_j_ws(p);
    char *end = NULL;
    errno = 0;
    long long v = strtoll(*p, &end, 10);
    if (end == *p || errno == ERANGE) return false;
    if (*end == '.' || *end == 'e' || *end == 'E') {
        errno = 0;
        double dv = strtod(*p, &end);
        if (end == *p || errno == ERANGE || !isfinite(dv)) return false;
        *out = (int64_t)dv;
    } else {
        *out = (int64_t)v;
    }
    *p = end;
    return true;
}

static bool velox_j_parse_f64(const char **p, double *out) {
    velox_j_ws(p);
    char *end = NULL;
    errno = 0;
    double v = strtod(*p, &end);
    if (end == *p || errno == ERANGE) return false;
    *out = v;
    *p = end;
    return true;
}

static bool velox_j_parse_bool(const char **p, bool *out) {
    velox_j_ws(p);
    if (strncmp(*p, "true", 4) == 0 && !isalnum((unsigned char)(*p)[4]) && (*p)[4] != '_') { *out = true; *p += 4; return true; }
    if (strncmp(*p, "false", 5) == 0 && !isalnum((unsigned char)(*p)[5]) && (*p)[5] != '_') { *out = false; *p += 5; return true; }
    return false;
}

static bool velox_j_parse_str(const char **p, char **out) {
    velox_j_ws(p);
    if (**p != '"') return false;
    (*p)++;
    velox_jbuf_t b;
    velox_jbuf_init(&b);
    while (**p && **p != '"') {
        char c = *(*p)++;
        if (c == '\\') {
            char e = *(*p)++;
            if (!e) { free(b.data); return false; }
            if (e == '"' || e == '\\' || e == '/') velox_jbuf_ch(&b, e);
            else if (e == 'b') velox_jbuf_ch(&b, '\b');
            else if (e == 'f') velox_jbuf_ch(&b, '\f');
            else if (e == 'n') velox_jbuf_ch(&b, '\n');
            else if (e == 'r') velox_jbuf_ch(&b, '\r');
            else if (e == 't') velox_jbuf_ch(&b, '\t');
            else if (e == 'u') {
                unsigned code = 0;
                for (int hi = 0; hi < 4; hi++) {
                    unsigned char hc = (unsigned char)(*p)[hi];
                    if (hc == '\0') { free(b.data); return false; }
                    unsigned d = 0;
                    if (hc >= '0' && hc <= '9') d = (unsigned)(hc - '0');
                    else if (hc >= 'a' && hc <= 'f') d = (unsigned)(hc - 'a' + 10);
                    else if (hc >= 'A' && hc <= 'F') d = (unsigned)(hc - 'A' + 10);
                    else { free(b.data); return false; }
                    code = (code << 4) | d;
                }
                *p += 4;
                if (code < 0x80) velox_jbuf_ch(&b, (char)code);
                else if (code < 0x800) {
                    velox_jbuf_ch(&b, (char)(0xC0 | (code >> 6)));
                    velox_jbuf_ch(&b, (char)(0x80 | (code & 0x3F)));
                } else {
                    velox_jbuf_ch(&b, (char)(0xE0 | (code >> 12)));
                    velox_jbuf_ch(&b, (char)(0x80 | ((code >> 6) & 0x3F)));
                    velox_jbuf_ch(&b, (char)(0x80 | (code & 0x3F)));
                }
            } else { free(b.data); return false; }
        } else {
            velox_jbuf_ch(&b, c);
        }
    }
    if (**p != '"') { free(b.data); return false; }
    (*p)++;
    *out = b.data;
    return true;
}

static bool velox_j_skip_val(const char **p) {
    velox_j_ws(p);
    if (**p == '"') {
        char *tmp = NULL;
        if (!velox_j_parse_str(p, &tmp)) return false;
        free(tmp);
        return true;
    }
    if (**p == '[') {
        (*p)++;
        velox_j_ws(p);
        if (**p == ']') { (*p)++; return true; }
        for (;;) {
            if (!velox_j_skip_val(p)) return false;
            velox_j_ws(p);
            if (**p == ',') { (*p)++; continue; }
            if (**p == ']') { (*p)++; return true; }
            return false;
        }
    }
    if (**p == '{') {
        (*p)++;
        velox_j_ws(p);
        if (**p == '}') { (*p)++; return true; }
        for (;;) {
            char *k = NULL;
            if (!velox_j_parse_str(p, &k)) return false;
            free(k);
            if (!velox_j_expect(p, ':')) return false;
            if (!velox_j_skip_val(p)) return false;
            velox_j_ws(p);
            if (**p == ',') { (*p)++; continue; }
            if (**p == '}') { (*p)++; return true; }
            return false;
        }
    }
    if (strncmp(*p, "true", 4) == 0 && !isalnum((unsigned char)(*p)[4]) && (*p)[4] != '_') { *p += 4; return true; }
    if (strncmp(*p, "false", 5) == 0 && !isalnum((unsigned char)(*p)[5]) && (*p)[5] != '_') { *p += 5; return true; }
    if (strncmp(*p, "null", 4) == 0 && !isalnum((unsigned char)(*p)[4]) && (*p)[4] != '_') { *p += 4; return true; }
    double dv = 0;
    return velox_j_parse_f64(p, &dv);
}

/* Bounded concurrency limiter for thread-safe parallel for / par_map foreign blocks */
static pthread_mutex_t velox_foreign_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t velox_foreign_cv = PTHREAD_COND_INITIALIZER;
static int velox_foreign_active = 0;
static int velox_foreign_limit = 0;

static int velox_foreign_get_limit(void) {
    if (velox_foreign_limit > 0) return velox_foreign_limit;
    const char *env = getenv("VELOX_MAX_FOREIGN_PROCS");
    if (env && atoi(env) > 0) {
        velox_foreign_limit = atoi(env);
        return velox_foreign_limit;
    }
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    if (n < 1) n = 4;
    if (n > 8) n = 8;
    velox_foreign_limit = (int)n;
    return velox_foreign_limit;
}

static void velox_foreign_acquire(void) {
    pthread_mutex_lock(&velox_foreign_mu);
    int lim = velox_foreign_get_limit();
    while (velox_foreign_active >= lim) {
        pthread_cond_wait(&velox_foreign_cv, &velox_foreign_mu);
    }
    velox_foreign_active++;
    pthread_mutex_unlock(&velox_foreign_mu);
}

static void velox_foreign_release(void) {
    pthread_mutex_lock(&velox_foreign_mu);
    velox_foreign_active--;
    pthread_cond_signal(&velox_foreign_cv);
    pthread_mutex_unlock(&velox_foreign_mu);
}

static int64_t velox_foreign_default_timeout_ms(void) {
    const char *env = getenv("VELOX_FOREIGN_TIMEOUT_MS");
    if (env) {
        int64_t v = strtoll(env, NULL, 10);
        if (v > 0) return v;
    }
    return 30000;
}

static size_t velox_foreign_max_bytes(void) {
    const char *env = getenv("VELOX_FOREIGN_MAX_BYTES");
    if (env) {
        long long v = strtoll(env, NULL, 10);
        if (v > 0) return (size_t)v;
    }
    return 16u * 1024u * 1024u;
}

static char **velox_build_clean_env(bool inherit_all) {
    if (inherit_all) {
        size_t n = 0;
        if (environ) {
            while (environ[n]) n++;
        }
        char **ep = (char **)malloc((n + 2) * sizeof(char *));
        if (!ep) velox_panic("oom in foreign env");
        for (size_t i = 0; i < n; i++) ep[i] = environ[i];
        ep[n] = (char *)"VELOX_RET_FD=3";
        ep[n + 1] = NULL;
        return ep;
    }
    static const char *allow[] = {
        "PATH", "HOME", "TMPDIR", "LANG", "LC_ALL", "PYTHONPATH", "NODE_PATH", NULL
    };
    char **ep = (char **)malloc(16 * sizeof(char *));
    if (!ep) velox_panic("oom in foreign env");
    size_t k = 0;
    for (int i = 0; allow[i]; i++) {
        const char *val = getenv(allow[i]);
        if (val) {
            size_t len = strlen(allow[i]) + strlen(val) + 2;
            char *kv = (char *)malloc(len);
            if (!kv) velox_panic("oom in foreign env");
            snprintf(kv, len, "%s=%s", allow[i], val);
            ep[k++] = kv;
        }
    }
    ep[k++] = strdup("VELOX_RET_FD=3");
    ep[k] = NULL;
    return ep;
}

static void velox_free_clean_env(char **ep, bool inherit_all) {
    if (!ep) return;
    if (!inherit_all) {
        for (size_t i = 0; ep[i]; i++) free(ep[i]);
    }
    free(ep);
}

static uint64_t velox_fnv1a(const char *s, size_t n) {
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < n; i++) {
        h ^= (unsigned char)s[i];
        h *= 1099511628211ULL;
    }
    return h;
}

static bool velox_write_all_fd(int fd, const char *buf, size_t len) {
    size_t off = 0;
    while (off < len) {
        ssize_t n = write(fd, buf + off, len - off);
        if (n > 0) off += (size_t)n;
        else if (n < 0 && errno == EINTR) continue;
        else return false;
    }
    return true;
}

static bool velox_spawn_exec(
    char *const argv[],
    const char *stdin_json,
    bool capture_stdout,
    bool inherit_env,
    int64_t timeout_ms,
    char **out_stdout,
    char **out_ret_json,
    char **out_err
) {
    if (out_stdout) *out_stdout = NULL;
    if (out_ret_json) *out_ret_json = NULL;
    if (out_err) *out_err = NULL;

    signal(SIGPIPE, SIG_IGN);
    fflush(stdout);
    fflush(stderr);

    int in_pfd[2] = {-1, -1};
    int out_pfd[2] = {-1, -1};
    int ret_pfd[2] = {-1, -1};

    if (pipe(in_pfd) != 0 || pipe(ret_pfd) != 0 || (capture_stdout && pipe(out_pfd) != 0)) {
        if (in_pfd[0] >= 0) { close(in_pfd[0]); close(in_pfd[1]); }
        if (out_pfd[0] >= 0) { close(out_pfd[0]); close(out_pfd[1]); }
        if (ret_pfd[0] >= 0) { close(ret_pfd[0]); close(ret_pfd[1]); }
        if (out_err) *out_err = strdup("pipe creation failed");
        return false;
    }

    velox_foreign_acquire();

    posix_spawn_file_actions_t fa;
    posix_spawnattr_t attr;
    posix_spawn_file_actions_init(&fa);
    posix_spawnattr_init(&attr);
    posix_spawnattr_setflags(&attr, POSIX_SPAWN_SETPGROUP);
    posix_spawnattr_setpgroup(&attr, 0);

    posix_spawn_file_actions_adddup2(&fa, in_pfd[0], STDIN_FILENO);
    posix_spawn_file_actions_addclose(&fa, in_pfd[0]);
    posix_spawn_file_actions_addclose(&fa, in_pfd[1]);

    if (capture_stdout) {
        posix_spawn_file_actions_adddup2(&fa, out_pfd[1], STDOUT_FILENO);
        posix_spawn_file_actions_addclose(&fa, out_pfd[0]);
        posix_spawn_file_actions_addclose(&fa, out_pfd[1]);
    }

    posix_spawn_file_actions_adddup2(&fa, ret_pfd[1], 3);
    posix_spawn_file_actions_addclose(&fa, ret_pfd[0]);
    posix_spawn_file_actions_addclose(&fa, ret_pfd[1]);

    char **envp = velox_build_clean_env(inherit_env);
    pid_t pid = -1;
    int rc = posix_spawnp(&pid, argv[0], &fa, &attr, argv, envp);

    posix_spawn_file_actions_destroy(&fa);
    posix_spawnattr_destroy(&attr);
    velox_free_clean_env(envp, inherit_env);

    close(in_pfd[0]);
    close(ret_pfd[1]);
    if (capture_stdout) close(out_pfd[1]);

    if (rc != 0) {
        close(in_pfd[1]);
        close(ret_pfd[0]);
        if (capture_stdout) close(out_pfd[0]);
        velox_foreign_release();
        if (out_err) *out_err = strdup("failed to spawn foreign runtime");
        return false;
    }

    if (stdin_json && stdin_json[0]) {
        (void)velox_write_all_fd(in_pfd[1], stdin_json, strlen(stdin_json));
    }
    close(in_pfd[1]);

    size_t max_bytes = velox_foreign_max_bytes();
    int64_t deadline_ms = (int64_t)velox_now_ms() + (timeout_ms > 0 ? timeout_ms : velox_foreign_default_timeout_ms());

    velox_jbuf_t stdout_buf, ret_buf;
    velox_jbuf_init(&stdout_buf);
    velox_jbuf_init(&ret_buf);

    bool out_open = capture_stdout;
    bool ret_open = true;
    bool timed_out = false;
    bool overflow = false;

    while (out_open || ret_open) {
        int64_t rem = deadline_ms - (int64_t)velox_now_ms();
        if (rem <= 0) { timed_out = true; break; }
        struct pollfd fds[2];
        int nfds = 0;
        int out_idx = -1, ret_idx = -1;
        if (out_open) { out_idx = nfds; fds[nfds].fd = out_pfd[0]; fds[nfds].events = POLLIN; nfds++; }
        if (ret_open) { ret_idx = nfds; fds[nfds].fd = ret_pfd[0]; fds[nfds].events = POLLIN; nfds++; }
        int pr = poll(fds, nfds, (int)(rem > 60000 ? 60000 : rem));
        if (pr < 0) {
            if (errno == EINTR) continue;
            break;
        }
        if (pr == 0) continue;
        char chunk[4096];
        if (out_idx >= 0 && (fds[out_idx].revents & (POLLIN | POLLHUP | POLLERR))) {
            ssize_t n = read(out_pfd[0], chunk, sizeof(chunk));
            if (n > 0) {
                if (stdout_buf.len + (size_t)n > max_bytes) { overflow = true; break; }
                velox_jbuf_reserve(&stdout_buf, (size_t)n);
                memcpy(stdout_buf.data + stdout_buf.len, chunk, (size_t)n);
                stdout_buf.len += (size_t)n;
                stdout_buf.data[stdout_buf.len] = '\0';
            } else if (n == 0 || (n < 0 && errno != EINTR)) {
                out_open = false;
            }
        }
        if (ret_idx >= 0 && (fds[ret_idx].revents & (POLLIN | POLLHUP | POLLERR))) {
            ssize_t n = read(ret_pfd[0], chunk, sizeof(chunk));
            if (n > 0) {
                if (ret_buf.len + (size_t)n > max_bytes) { overflow = true; break; }
                velox_jbuf_reserve(&ret_buf, (size_t)n);
                memcpy(ret_buf.data + ret_buf.len, chunk, (size_t)n);
                ret_buf.len += (size_t)n;
                ret_buf.data[ret_buf.len] = '\0';
            } else if (n == 0 || (n < 0 && errno != EINTR)) {
                ret_open = false;
            }
        }
    }

    if (timed_out || overflow) {
        kill(-pid, SIGKILL);
    }
    if (capture_stdout) close(out_pfd[0]);
    close(ret_pfd[0]);

    int st = 0;
    while (waitpid(pid, &st, 0) < 0 && errno == EINTR) {}
    velox_foreign_release();

    if (timed_out) {
        free(stdout_buf.data);
        free(ret_buf.data);
        if (out_err) *out_err = strdup("foreign block timed out");
        return false;
    }
    if (overflow) {
        free(stdout_buf.data);
        free(ret_buf.data);
        if (out_err) *out_err = strdup("foreign output exceeded limit");
        return false;
    }
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        free(stdout_buf.data);
        free(ret_buf.data);
        if (out_err) *out_err = strdup("foreign block exited with non-zero status");
        return false;
    }

    while (stdout_buf.len > 0 && (stdout_buf.data[stdout_buf.len - 1] == '\n' || stdout_buf.data[stdout_buf.len - 1] == '\r')) {
        stdout_buf.data[--stdout_buf.len] = '\0';
    }
    if (out_stdout) *out_stdout = stdout_buf.data; else free(stdout_buf.data);
    if (out_ret_json) *out_ret_json = ret_buf.data; else free(ret_buf.data);
    return true;
}

static bool velox_foreign_compile_cached(
    const char *lang,
    const char *ext,
    const char *source,
    bool inherit_env,
    int64_t timeout_ms,
    char *out_bin,
    size_t out_bin_sz,
    char **out_err
) {
    const char *tmp_root = getenv("TMPDIR");
    if (!tmp_root || !tmp_root[0]) tmp_root = "/tmp";
    char cache_dir[512];
    snprintf(cache_dir, sizeof(cache_dir), "%s/velox-foreign-cache-%lu", tmp_root, (unsigned long)getuid());
    mkdir(cache_dir, 0700);
    chmod(cache_dir, 0700);

    uint64_t h = velox_fnv1a(source, strlen(source));
    snprintf(out_bin, out_bin_sz, "%s/%s_%016llx", cache_dir, lang, (unsigned long long)h);
    if (access(out_bin, X_OK) == 0) {
        return true;
    }

    char tmpl[512];
    snprintf(tmpl, sizeof(tmpl), "%s/vx_fx_XXXXXX", tmp_root);
    char *workdir = mkdtemp(tmpl);
    if (!workdir) {
        if (out_err) *out_err = strdup("failed to create temp dir for foreign compile");
        return false;
    }
    chmod(workdir, 0700);

    char src_path[640], tmp_bin[640];
    if (strcmp(lang, "java") == 0) {
        snprintf(src_path, sizeof(src_path), "%s/VeloxForeign.java", workdir);
    } else {
        snprintf(src_path, sizeof(src_path), "%s/prog.%s", workdir, ext);
    }
    snprintf(tmp_bin, sizeof(tmp_bin), "%s/prog.out", workdir);
    FILE *fp = fopen(src_path, "wb");
    if (!fp) {
        if (out_err) *out_err = strdup("failed to write foreign source file");
        return false;
    }
    fwrite(source, 1, strlen(source), fp);
    fclose(fp);

    bool ok = false;
    char *c_err = NULL;
    if (strcmp(lang, "c") == 0) {
        char *argv[] = {(char *)"cc", (char *)"-O2", src_path, (char *)"-o", tmp_bin, (char *)"-lm", NULL};
        ok = velox_spawn_exec(argv, "", false, inherit_env, timeout_ms, NULL, NULL, &c_err);
    } else if (strcmp(lang, "cpp") == 0) {
        char *argv[] = {(char *)"c++", (char *)"-O2", (char *)"-std=c++17", src_path, (char *)"-o", tmp_bin, NULL};
        ok = velox_spawn_exec(argv, "", false, inherit_env, timeout_ms, NULL, NULL, &c_err);
    } else if (strcmp(lang, "rust") == 0) {
        char *argv[] = {(char *)"rustc", (char *)"-O", src_path, (char *)"-o", tmp_bin, NULL};
        ok = velox_spawn_exec(argv, "", false, inherit_env, timeout_ms, NULL, NULL, &c_err);
    } else if (strcmp(lang, "go") == 0) {
        char *argv[] = {(char *)"go", (char *)"build", (char *)"-o", tmp_bin, src_path, NULL};
        ok = velox_spawn_exec(argv, "", false, inherit_env, timeout_ms, NULL, NULL, &c_err);
    } else if (strcmp(lang, "java") == 0) {
        char *argv[] = {(char *)"javac", src_path, NULL};
        ok = velox_spawn_exec(argv, "", false, inherit_env, timeout_ms, NULL, NULL, &c_err);
        if (ok) {
            if (c_err) { free(c_err); c_err = NULL; }
            if (rename(workdir, out_bin) == 0 || access(out_bin, X_OK) == 0) {
                return true;
            }
            snprintf(out_bin, out_bin_sz, "%s", workdir);
            return true;
        }
    }

    if (!ok) {
        unlink(src_path);
        unlink(tmp_bin);
        rmdir(workdir);
        if (out_err) *out_err = c_err ? c_err : strdup("foreign compilation failed");
        return false;
    }
    if (c_err) free(c_err);
    if (rename(tmp_bin, out_bin) != 0) {
        /* Copy fallback if cross-device */
        FILE *in = fopen(tmp_bin, "rb");
        FILE *out = fopen(out_bin, "wb");
        if (in && out) {
            char buf[4096];
            size_t r;
            while ((r = fread(buf, 1, sizeof(buf), in)) > 0) fwrite(buf, 1, r, out);
        }
        if (in) fclose(in);
        if (out) fclose(out);
        chmod(out_bin, 0700);
        unlink(tmp_bin);
    }
    unlink(src_path);
    rmdir(workdir);
    return access(out_bin, X_OK) == 0;
}

typedef struct {
    pthread_mutex_t mu;
    pid_t pid;
    int in_fd;
    int out_fd;
    const char *bin;
    const char *arg1;
    const char *arg2;
    const char *stub;
} velox_warm_worker;

static const char *velox_py_stub =
    "import sys, os, json, io\n"
    "_vx_real_write = os.write\n"
    "_vx_ret_buf = []\n"
    "def _vx_fake_write(fd, data):\n"
    "    if fd == 999:\n"
    "        _vx_ret_buf.append(data.decode('utf-8') if isinstance(data, (bytes, bytearray)) else str(data))\n"
    "        return len(data)\n"
    "    return _vx_real_write(fd, data)\n"
    "os.write = _vx_fake_write\n"
    "os.environ['VELOX_RET_FD'] = '999'\n"
    "_vx_saved_stdin = sys.stdin\n"
    "_vx_saved_stdout = sys.stdout\n"
    "for _vx_line in _vx_saved_stdin:\n"
    "    _vx_ret_buf.clear()\n"
    "    _vx_cap_out = io.StringIO()\n"
    "    try:\n"
    "        _vx_req = json.loads(_vx_line)\n"
    "        _vx_ns = {'__name__': '__velox_warm__'}\n"
    "        sys.stdin = io.StringIO(_vx_req.get('stdin', '{}'))\n"
    "        sys.stdout = _vx_cap_out\n"
    "        exec(compile(_vx_req['code'], '<velox>', 'exec'), _vx_ns, _vx_ns)\n"
    "        _vx_resp = 'OK:' + ''.join(_vx_ret_buf)\n"
    "    except Exception as _vx_e:\n"
    "        _vx_resp = 'ERR:' + str(_vx_e).replace('\\n', ' ')\n"
    "    finally:\n"
    "        sys.stdin = _vx_saved_stdin\n"
    "        sys.stdout = _vx_saved_stdout\n"
    "    _vx_saved_stdout.write(_vx_resp.replace('\\n', '') + '\\n')\n"
    "    _vx_saved_stdout.flush()\n";

static const char *velox_js_stub =
    "const _rl = require('readline').createInterface({ input: process.stdin, crlfDelay: Infinity });\n"
    "const _fs = require('fs');\n"
    "const _realRead = _fs.readFileSync.bind(_fs);\n"
    "const _realWrite = _fs.writeSync.bind(_fs);\n"
    "let _curStdin = '{}';\n"
    "let _retBuf = [];\n"
    "_fs.readFileSync = (fd, enc) => fd === 0 ? (enc ? _curStdin : Buffer.from(_curStdin)) : _realRead(fd, enc);\n"
    "_fs.writeSync = (fd, data, ...rest) => { if (fd === 999) { _retBuf.push(String(data)); return String(data).length; } return _realWrite(fd, data, ...rest); };\n"
    "process.env.VELOX_RET_FD = '999';\n"
    "const _origLog = console.log;\n"
    "console.log = () => {};\n"
    "_rl.on('line', (line) => {\n"
    "  _retBuf = [];\n"
    "  let resp;\n"
    "  try {\n"
    "    const req = JSON.parse(line);\n"
    "    _curStdin = req.stdin || '{}';\n"
    "    const fn = new Function('require', 'process', 'console', req.code);\n"
    "    fn(require, process, console);\n"
    "    resp = 'OK:' + _retBuf.join('');\n"
    "  } catch (e) {\n"
    "    resp = 'ERR:' + String(e).replace(/\\n/g, ' ');\n"
    "  }\n"
    "  process.stdout.write(resp.replace(/\\n/g, '') + '\\n');\n"
    "});\n";

#define VELOX_WARM_POOL_SIZE 4

static velox_warm_worker velox_py_pool[VELOX_WARM_POOL_SIZE] = {
    { PTHREAD_MUTEX_INITIALIZER, -1, -1, -1, "python3", "-u", "-c", NULL },
    { PTHREAD_MUTEX_INITIALIZER, -1, -1, -1, "python3", "-u", "-c", NULL },
    { PTHREAD_MUTEX_INITIALIZER, -1, -1, -1, "python3", "-u", "-c", NULL },
    { PTHREAD_MUTEX_INITIALIZER, -1, -1, -1, "python3", "-u", "-c", NULL },
};
static velox_warm_worker velox_js_pool[VELOX_WARM_POOL_SIZE] = {
    { PTHREAD_MUTEX_INITIALIZER, -1, -1, -1, "node", "-e", NULL, NULL },
    { PTHREAD_MUTEX_INITIALIZER, -1, -1, -1, "node", "-e", NULL, NULL },
    { PTHREAD_MUTEX_INITIALIZER, -1, -1, -1, "node", "-e", NULL, NULL },
    { PTHREAD_MUTEX_INITIALIZER, -1, -1, -1, "node", "-e", NULL, NULL },
};
static _Atomic unsigned int velox_warm_rr = 0;

static velox_warm_worker *velox_pick_warm_worker(velox_warm_worker *pool) {
    unsigned int start = atomic_fetch_add(&velox_warm_rr, 1u) % VELOX_WARM_POOL_SIZE;
    for (unsigned int i = 0; i < VELOX_WARM_POOL_SIZE; i++) {
        velox_warm_worker *w = &pool[(start + i) % VELOX_WARM_POOL_SIZE];
        if (pthread_mutex_trylock(&w->mu) == 0) {
            return w;
        }
    }
    velox_warm_worker *fallback = &pool[start];
    pthread_mutex_lock(&fallback->mu);
    return fallback;
}

static void velox_warm_worker_reset_locked(velox_warm_worker *w) {
    if (w->in_fd >= 0) { close(w->in_fd); w->in_fd = -1; }
    if (w->out_fd >= 0) { close(w->out_fd); w->out_fd = -1; }
    if (w->pid > 0) {
        kill(-w->pid, SIGKILL);
        int st = 0;
        waitpid(w->pid, &st, 0);
        w->pid = -1;
    }
}

static bool velox_json_append_str(char **buf, size_t *len, size_t *cap, const char *s) {
    if (!s) s = "";
    size_t slen = strlen(s);
    size_t need = *len + slen * 6 + 3;
    if (need > *cap) {
        size_t ncap = *cap ? *cap * 2 : 1024;
        while (ncap < need) ncap *= 2;
        char *nb = (char *)realloc(*buf, ncap);
        if (!nb) return false;
        *buf = nb;
        *cap = ncap;
    }
    char *p = *buf + *len;
    *p++ = '"';
    for (size_t i = 0; i < slen; i++) {
        unsigned char c = (unsigned char)s[i];
        switch (c) {
            case '"': *p++ = '\\'; *p++ = '"'; break;
            case '\\': *p++ = '\\'; *p++ = '\\'; break;
            case '\n': *p++ = '\\'; *p++ = 'n'; break;
            case '\r': *p++ = '\\'; *p++ = 'r'; break;
            case '\t': *p++ = '\\'; *p++ = 't'; break;
            default:
                if (c < 0x20) {
                    p += sprintf(p, "\\u%04x", (unsigned int)c);
                } else {
                    *p++ = (char)c;
                }
        }
    }
    *p++ = '"';
    *p = '\0';
    *len = (size_t)(p - *buf);
    return true;
}

static bool velox_warm_worker_start_locked(velox_warm_worker *w, const char *stub_code) {
    if (w->pid > 0) return true;
    signal(SIGPIPE, SIG_IGN);
    int in_p[2], out_p[2];
    if (pipe(in_p) != 0) return false;
    if (pipe(out_p) != 0) { close(in_p[0]); close(in_p[1]); return false; }
    posix_spawn_file_actions_t fa;
    posix_spawnattr_t attr;
    posix_spawn_file_actions_init(&fa);
    posix_spawnattr_init(&attr);
    posix_spawnattr_setflags(&attr, POSIX_SPAWN_SETPGROUP);
    posix_spawnattr_setpgroup(&attr, 0);
    posix_spawn_file_actions_adddup2(&fa, in_p[0], STDIN_FILENO);
    posix_spawn_file_actions_adddup2(&fa, out_p[1], STDOUT_FILENO);
    posix_spawn_file_actions_addclose(&fa, in_p[0]);
    posix_spawn_file_actions_addclose(&fa, in_p[1]);
    posix_spawn_file_actions_addclose(&fa, out_p[0]);
    posix_spawn_file_actions_addclose(&fa, out_p[1]);
    char *argv[5];
    int argc = 0;
    argv[argc++] = (char *)w->bin;
    if (w->arg1) argv[argc++] = (char *)w->arg1;
    if (w->arg2) argv[argc++] = (char *)w->arg2;
    argv[argc++] = (char *)stub_code;
    argv[argc] = NULL;
    char *envp[16];
    int envc = 0;
    const char *safe_keys[] = {"PATH", "HOME", "LANG", "TMPDIR", NULL};
    for (int i = 0; safe_keys[i]; i++) {
        const char *val = getenv(safe_keys[i]);
        if (val && envc < 15) {
            size_t n = strlen(safe_keys[i]) + strlen(val) + 2;
            char *kv = (char *)malloc(n);
            if (kv) { snprintf(kv, n, "%s=%s", safe_keys[i], val); envp[envc++] = kv; }
        }
    }
    envp[envc] = NULL;
    pid_t pid = -1;
    int rc = posix_spawnp(&pid, w->bin, &fa, &attr, argv, envp);
    posix_spawn_file_actions_destroy(&fa);
    posix_spawnattr_destroy(&attr);
    for (int i = 0; i < envc; i++) free(envp[i]);
    close(in_p[0]);
    close(out_p[1]);
    if (rc != 0 || pid <= 0) {
        close(in_p[1]);
        close(out_p[0]);
        return false;
    }
    w->pid = pid;
    w->in_fd = in_p[1];
    w->out_fd = out_p[0];
    return true;
}

static bool velox_warm_worker_exec(
    velox_warm_worker *pool,
    const char *stub_code,
    const char *code,
    const char *stdin_json,
    int64_t timeout_ms,
    char **out_ret_json,
    char **out_err
) {
    velox_warm_worker *w = velox_pick_warm_worker(pool);
    if (!velox_warm_worker_start_locked(w, stub_code)) {
        pthread_mutex_unlock(&w->mu);
        return false;
    }
    char *req = (char *)malloc(1024);
    if (!req) { pthread_mutex_unlock(&w->mu); return false; }
    size_t rlen = 0, rcap = 1024;
    const char *pfx = "{\"code\":";
    size_t pl = strlen(pfx);
    memcpy(req, pfx, pl); rlen = pl; req[rlen] = '\0';
    if (!velox_json_append_str(&req, &rlen, &rcap, code)) { free(req); pthread_mutex_unlock(&w->mu); return false; }
    const char *mid = ",\"stdin\":";
    size_t ml = strlen(mid);
    if (rlen + ml + 3 > rcap) { rcap = (rlen + ml + 3) * 2; char *nb = (char *)realloc(req, rcap); if (!nb) { free(req); pthread_mutex_unlock(&w->mu); return false; } req = nb; }
    memcpy(req + rlen, mid, ml); rlen += ml; req[rlen] = '\0';
    if (!velox_json_append_str(&req, &rlen, &rcap, stdin_json ? stdin_json : "{}")) { free(req); pthread_mutex_unlock(&w->mu); return false; }
    if (rlen + 3 > rcap) { rcap += 8; char *nb = (char *)realloc(req, rcap); if (!nb) { free(req); pthread_mutex_unlock(&w->mu); return false; } req = nb; }
    req[rlen++] = '}'; req[rlen++] = '\n'; req[rlen] = '\0';

    size_t sent = 0;
    while (sent < rlen) {
        ssize_t nw = write(w->in_fd, req + sent, rlen - sent);
        if (nw <= 0) {
            if (errno == EINTR) continue;
            free(req);
            velox_warm_worker_reset_locked(w);
            pthread_mutex_unlock(&w->mu);
            return false;
        }
        sent += (size_t)nw;
    }
    free(req);

    int64_t deadline = (int64_t)velox_now_ms() + (timeout_ms > 0 ? timeout_ms : velox_foreign_default_timeout_ms());
    char *resp = NULL;
    size_t slen = 0, scap = 0;
    bool got_nl = false;
    while (!got_nl) {
        int64_t rem = deadline - (int64_t)velox_now_ms();
        if (rem <= 0) {
            free(resp);
            velox_warm_worker_reset_locked(w);
            if (out_err) *out_err = strdup("foreign block timed out");
            pthread_mutex_unlock(&w->mu);
            return false;
        }
        struct pollfd pfd = { w->out_fd, POLLIN, 0 };
        int pr = poll(&pfd, 1, (int)(rem > 5000 ? 5000 : rem));
        if (pr < 0) {
            if (errno == EINTR) continue;
            free(resp);
            velox_warm_worker_reset_locked(w);
            pthread_mutex_unlock(&w->mu);
            return false;
        }
        if (pr == 0) continue;
        char chunk[4096];
        ssize_t nr = read(w->out_fd, chunk, sizeof(chunk));
        if (nr <= 0) {
            free(resp);
            velox_warm_worker_reset_locked(w);
            pthread_mutex_unlock(&w->mu);
            return false;
        }
        if (slen + (size_t)nr + 1 > scap) {
            size_t ncap = scap ? scap * 2 : 4096;
            while (ncap < slen + (size_t)nr + 1) ncap *= 2;
            char *nb = (char *)realloc(resp, ncap);
            if (!nb) { free(resp); velox_warm_worker_reset_locked(w); pthread_mutex_unlock(&w->mu); return false; }
            resp = nb; scap = ncap;
        }
        memcpy(resp + slen, chunk, (size_t)nr);
        slen += (size_t)nr;
        resp[slen] = '\0';
        if (memchr(chunk, '\n', (size_t)nr)) got_nl = true;
    }
    pthread_mutex_unlock(&w->mu);
    if (slen > 0 && resp[slen - 1] == '\n') resp[--slen] = '\0';
    if (strncmp(resp, "OK:", 3) == 0) {
        if (out_ret_json) *out_ret_json = strdup(resp + 3);
        free(resp);
        return true;
    }
    if (strncmp(resp, "ERR:", 4) == 0) {
        if (out_err) *out_err = strdup(resp + 4);
    }
    free(resp);
    return false;
}

static bool velox_foreign_run(
    const char *lang,
    const char *code,
    const char *stdin_json,
    bool capture_stdout,
    bool inherit_env,
    int64_t timeout_ms,
    char **out_stdout,
    char **out_ret_json,
    char **out_err
) {
    if (!capture_stdout && !inherit_env && out_ret_json != NULL) {
        if (strcmp(lang, "python") == 0) {
            if (velox_warm_worker_exec(velox_py_pool, velox_py_stub, code, stdin_json, timeout_ms, out_ret_json, out_err)) {
                return true;
            }
            if (out_err && *out_err && strstr(*out_err, "timed out")) return false;
        } else if (strcmp(lang, "js") == 0) {
            if (velox_warm_worker_exec(velox_js_pool, velox_js_stub, code, stdin_json, timeout_ms, out_ret_json, out_err)) {
                return true;
            }
            if (out_err && *out_err && strstr(*out_err, "timed out")) return false;
        }
    }
    if (strcmp(lang, "python") == 0) {
        char *argv[] = {(char *)"python3", (char *)"-c", (char *)code, NULL};
        return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
    }
    if (strcmp(lang, "js") == 0) {
        char *argv[] = {(char *)"node", (char *)"-e", (char *)code, NULL};
        return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
    }
    if (strcmp(lang, "ts") == 0) {
        char *argv[] = {(char *)"node", (char *)"--experimental-strip-types", (char *)"-e", (char *)code, NULL};
        return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
    }
    if (strcmp(lang, "ruby") == 0) {
        char *argv[] = {(char *)"ruby", (char *)"-e", (char *)code, NULL};
        return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
    }
    if (strcmp(lang, "lua") == 0) {
        char *argv[] = {(char *)"lua", (char *)"-e", (char *)code, NULL};
        return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
    }
    if (strcmp(lang, "r") == 0) {
        char *argv[] = {(char *)"Rscript", (char *)"-e", (char *)code, NULL};
        return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
    }
    if (strcmp(lang, "julia") == 0) {
        char *argv[] = {(char *)"julia", (char *)"-e", (char *)code, NULL};
        return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
    }
    if (strcmp(lang, "sh") == 0) {
        char *argv[] = {(char *)"/bin/sh", (char *)"-c", (char *)code, NULL};
        return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
    }
    const char *ext = strcmp(lang, "cpp") == 0 ? "cpp"
        : strcmp(lang, "rust") == 0 ? "rs"
        : strcmp(lang, "go") == 0 ? "go"
        : strcmp(lang, "java") == 0 ? "java"
        : "c";
    char bin_path[640];
    if (!velox_foreign_compile_cached(lang, ext, code, inherit_env, timeout_ms, bin_path, sizeof(bin_path), out_err)) {
        return false;
    }
    if (strcmp(lang, "java") == 0) {
        char *argv[] = {(char *)"java", (char *)"-cp", bin_path, (char *)"VeloxForeign", NULL};
        return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
    }
    char *argv[] = {bin_path, NULL};
    return velox_spawn_exec(argv, stdin_json, capture_stdout, inherit_env, timeout_ms, out_stdout, out_ret_json, out_err);
}
