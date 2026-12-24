use crate::ast::*;
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
struct CLoopFrame {
    velox_label: Option<String>,
    cont_c_label: String,
    brk_c_label: String,
    res_var: Option<String>,
}

#[derive(Clone)]
struct TxFrame {
    snapshots: Vec<(String, String)>,
    end_label: String,
    rb_flag: String,
}

pub struct CEmitter {
    out: String,
    fn_ret: HashMap<String, Ty>,
    fn_defs: HashMap<String, Vec<(String, Ty, Option<Expr>)>>,
    var_ty: HashMap<String, Ty>, // Local variable types in the current function
    static_ty: HashMap<String, Ty>,
    struct_fields: HashMap<String, HashMap<String, Ty>>,
    enum_defs: HashMap<String, EnumDef>,
    defer_stack: Vec<Vec<Stmt>>,
    trace_stack: Vec<(String, String, String)>,
    loop_labels: Vec<CLoopFrame>,
    tx_stack: Vec<TxFrame>,
    in_spawn_ret: Option<Ty>,
    in_timeout: bool,
    current_ensures: Vec<Expr>,
    hoisted_defs: String,
    named_locks: HashSet<String>,
    error: Option<String>,
    current_fn: String,
    temp_counter: usize,
    extern_fns: HashSet<String>,
    foreign_inherit_env: bool,
    protect: bool,
}

impl CEmitter {
    pub fn new() -> Self {
        Self {
            out: String::new(),
            fn_ret: HashMap::new(),
            fn_defs: HashMap::new(),
            var_ty: HashMap::new(),
            static_ty: HashMap::new(),
            struct_fields: HashMap::new(),
            enum_defs: HashMap::new(),
            defer_stack: Vec::new(),
            trace_stack: Vec::new(),
            loop_labels: Vec::new(),
            tx_stack: Vec::new(),
            in_spawn_ret: None,
            in_timeout: false,
            current_ensures: Vec::new(),
            hoisted_defs: String::new(),
            named_locks: HashSet::new(),
            error: None,
            current_fn: String::new(),
            temp_counter: 0,
            extern_fns: HashSet::new(),
            foreign_inherit_env: false,
            protect: false,
        }
    }

    pub fn with_foreign_inherit_env(mut self, inherit: bool) -> Self {
        self.foreign_inherit_env = inherit;
        self
    }

    pub fn with_protect(mut self, protect: bool) -> Self {
        self.protect = protect;
        self
    }

    pub fn emit(&mut self, p: &Program) -> Result<String, String> {
        self.emit_inner(p, false)
    }

    pub fn emit_tests(&mut self, p: &Program) -> Result<String, String> {
        self.emit_inner(p, true)
    }

    fn emit_inner(&mut self, p: &Program, test_mode: bool) -> Result<String, String> {
        self.extern_fns = p
            .fns
            .iter()
            .filter(|f| f.is_extern)
            .map(|f| f.name.clone())
            .collect();

        self.out.push_str(
            "#if !defined(__APPLE__) && !defined(_POSIX_C_SOURCE)\n#define _POSIX_C_SOURCE 200809L\n#endif\n",
        );
        self.out
            .push_str("#include <stdio.h>\n#include <stdint.h>\n#include <stdbool.h>\n#include <stdatomic.h>\n#include <stdlib.h>\n#include <string.h>\n#include <math.h>\n#include <time.h>\n#include <sys/stat.h>\n#include <unistd.h>\n#include <sys/wait.h>\n#include <pthread.h>\n#include <errno.h>\n\n");
        self.out.push_str(
            "static void velox_unlock_mutex(pthread_mutex_t **m) { if (m && *m) pthread_mutex_unlock(*m); }\nstatic pthread_mutex_t velox_global_lock = PTHREAD_MUTEX_INITIALIZER;\n\n",
        );
        self.out.push_str("typedef const char* velox_str;\n");
        self.out.push_str(
            "static double velox_now_ms(void) { struct timespec ts; clock_gettime(CLOCK_MONOTONIC, &ts); return (double)ts.tv_sec * 1000.0 + (double)ts.tv_nsec / 1000000.0; }\n",
        );
        self.out.push_str(
            "#ifdef __APPLE__\n#include <mach/mach.h>\nstatic int64_t velox_rss_mb(void) { struct mach_task_basic_info info; mach_msg_type_number_t cnt = MACH_TASK_BASIC_INFO_COUNT; if (task_info(mach_task_self(), MACH_TASK_BASIC_INFO, (task_info_t)&info, &cnt) != KERN_SUCCESS) return 0; return (int64_t)(info.resident_size / (1024 * 1024)); }\n#else\nstatic int64_t velox_rss_mb(void) { FILE *_sf = fopen(\"/proc/self/statm\", \"r\"); if (!_sf) return 0; long _pages = 0, _rss = 0; int _ok = fscanf(_sf, \"%ld %ld\", &_pages, &_rss); fclose(_sf); if (_ok != 2) return 0; long _psz = sysconf(_SC_PAGESIZE); return (int64_t)((_rss * _psz) / (1024 * 1024)); }\n#endif\n",
        );
        self.out.push_str(
            "typedef struct velox_arena_blk { struct velox_arena_blk *next; size_t used, cap; char data[]; } velox_arena_blk;\ntypedef struct { velox_arena_blk *head; } velox_arena;\nstatic __attribute__((unused)) void *velox_arena_alloc(velox_arena *a, size_t n) { n = (n + 7u) & ~7u; velox_arena_blk *b = a->head; if (!b || b->used + n > b->cap) { size_t cap = n > 4096u ? n : 4096u; b = (velox_arena_blk *)malloc(sizeof(velox_arena_blk) + cap); if (!b) return NULL; b->next = a->head; b->used = 0; b->cap = cap; a->head = b; } void *p = b->data + b->used; b->used += n; return p; }\nstatic __attribute__((unused)) void velox_arena_free(velox_arena *a) { velox_arena_blk *b = a->head; while (b) { velox_arena_blk *nx = b->next; free(b); b = nx; } a->head = NULL; }\n",
        );
        self.out.push_str(
            "typedef struct { double v, d; } velox_dual;\n\
             static __attribute__((unused)) velox_dual vd_add(velox_dual a, velox_dual b) { return (velox_dual){a.v + b.v, a.d + b.d}; }\n\
             static __attribute__((unused)) velox_dual vd_sub(velox_dual a, velox_dual b) { return (velox_dual){a.v - b.v, a.d - b.d}; }\n\
             static __attribute__((unused)) velox_dual vd_mul(velox_dual a, velox_dual b) { return (velox_dual){a.v * b.v, a.d * b.v + a.v * b.d}; }\n\
             static __attribute__((unused)) velox_dual vd_div(velox_dual a, velox_dual b) { return (velox_dual){a.v / b.v, (a.d * b.v - a.v * b.d) / (b.v * b.v)}; }\n\
             static __attribute__((unused)) velox_dual vd_neg(velox_dual a) { return (velox_dual){-a.v, -a.d}; }\n\
             static __attribute__((unused)) velox_dual vd_sin(velox_dual a) { return (velox_dual){sin(a.v), cos(a.v) * a.d}; }\n\
             static __attribute__((unused)) velox_dual vd_cos(velox_dual a) { return (velox_dual){cos(a.v), -sin(a.v) * a.d}; }\n\
             static __attribute__((unused)) velox_dual vd_exp(velox_dual a) { double e = exp(a.v); return (velox_dual){e, e * a.d}; }\n\
             static __attribute__((unused)) velox_dual vd_log(velox_dual a) { return (velox_dual){log(a.v), a.d / a.v}; }\n\
             static __attribute__((unused)) velox_dual vd_sqrt(velox_dual a) { double r = sqrt(a.v); return (velox_dual){r, a.d / (2.0 * r)}; }\n\
             static __attribute__((unused)) velox_dual vd_tanh(velox_dual a) { double t = tanh(a.v); return (velox_dual){t, (1.0 - t * t) * a.d}; }\n\
             static __attribute__((unused)) velox_dual vd_abs(velox_dual a) { return (velox_dual){fabs(a.v), a.v < 0.0 ? -a.d : (a.v > 0.0 ? a.d : 0.0)}; }\n",
        );
        self.out.push_str(
            "static __attribute__((unused)) int velox_memo_fresh(const char *p) { struct stat _ms; if (stat(p, &_ms) != 0) return 0; const char *_te = getenv(\"VELOX_MEMO_TTL_SEC\"); if (!_te || !*_te) return 1; long _ttl = strtol(_te, NULL, 10); if (_ttl <= 0) return 1; return (long)(time(NULL) - _ms.st_mtime) <= _ttl; }\n",
        );
        self.out.push_str(
            "#include <regex.h>\nstatic __attribute__((unused)) bool velox_regex_match(const char *pat, const char *txt) { if (!pat || !txt) return false; regex_t _re; if (regcomp(&_re, pat, REG_EXTENDED | REG_NOSUB) != 0) return false; int _mr = regexec(&_re, txt, 0, NULL, 0); regfree(&_re); return _mr == 0; }\n",
        );
        self.out.push_str(include_str!("stdlib_rt.c"));
        self.out.push('\n');
        if self.protect {
            self.out.push_str(
                "static void velox_panic(const char *msg) { (void)msg; fprintf(stderr, \"PANIC\\n\"); exit(1); }\nstatic const char *velox_dec_str(unsigned char *buf, size_t len, unsigned char key, _Atomic unsigned char *state) { if (atomic_load_explicit(state, memory_order_acquire) == 2) return (const char *)buf; unsigned char expected = 0; if (atomic_compare_exchange_strong_explicit(state, &expected, 1, memory_order_acq_rel, memory_order_acquire)) { for (size_t i = 0; i < len; i++) buf[i] ^= (unsigned char)(key + i); atomic_store_explicit(state, 2, memory_order_release); } else { while (atomic_load_explicit(state, memory_order_acquire) != 2) { /* spin until decoded */ } } return (const char *)buf; }\n",
            );
        } else {
            self.out.push_str(
                "static void velox_panic_at(const char *msg, const char *file, int line) { fprintf(stderr, \"PANIC: %s (at %s:%d)\\n\", msg, file, line); exit(1); }\n#define velox_panic(msg) velox_panic_at((msg), __FILE__, __LINE__)\n",
            );
        }
        self.out.push_str(
            "static void velox_sleep_ms(int64_t ms) { if (ms <= 0) velox_panic(\"sleep interval must be > 0\"); struct timespec req = { ms / 1000, (ms % 1000) * 1000000 }; if (nanosleep(&req, NULL) != 0) velox_panic(\"sleep_ms failed\"); }\n",
        );
        self.out.push_str(include_str!("foreign_rt.c"));
        self.out.push('\n');
        self.out.push_str(
            "typedef struct { int64_t start; int64_t end; bool inclusive; } velox_range;\n",
        );
        self.out.push_str(
            "static bool velox_range_contains(velox_range r, int64_t x) { return x >= r.start && (r.inclusive ? x <= r.end : x < r.end); }\n",
        );
        self.out.push_str(
            "static int64_t velox_range_len(velox_range r) { if (r.inclusive) { return r.end >= r.start ? (r.end - r.start + 1) : 0; } return r.end > r.start ? (r.end - r.start) : 0; }\n\n",
        );
        self.out.push_str(
            "static char *velox_strdup(const char *s) { size_t n = strlen(s) + 1; char *p = (char*)malloc(n); if (!p) { fprintf(stderr, \"Velox runtime error: out of memory\\n\"); exit(EXIT_FAILURE); } memcpy(p, s, n); return p; }\n\
             typedef struct { char *key; int64_t val; } velox_hm_entry;\n\
             typedef struct { velox_hm_entry *entries; size_t len; size_t cap; } velox_hashmap;\n\
             static velox_hashmap *velox_hm_new(void) { velox_hashmap *m = (velox_hashmap*)calloc(1, sizeof(velox_hashmap)); if (!m) { fprintf(stderr, \"Velox runtime error: out of memory\\n\"); exit(EXIT_FAILURE); } return m; }\n\
             static void velox_hm_set(velox_hashmap *m, const char *k, int64_t v) {\n\
               for (size_t i = 0; i < m->len; i++) { if (strcmp(m->entries[i].key, k) == 0) { m->entries[i].val = v; return; } }\n\
               if (m->len == m->cap) { size_t next = m->cap ? m->cap * 2 : 8; velox_hm_entry *ne = (velox_hm_entry*)realloc(m->entries, next * sizeof(velox_hm_entry)); if (!ne) { fprintf(stderr, \"Velox runtime error: out of memory\\n\"); exit(EXIT_FAILURE); } m->entries = ne; m->cap = next; }\n\
               m->entries[m->len].key = velox_strdup(k); m->entries[m->len].val = v; m->len++;\n\
             }\n\
             static bool velox_hm_has(velox_hashmap *m, const char *k) {\n\
               for (size_t i = 0; i < m->len; i++) { if (strcmp(m->entries[i].key, k) == 0) return true; }\n\
               return false;\n\
             }\n\
             static bool velox_hm_remove(velox_hashmap *m, const char *k) {\n\
               for (size_t i = 0; i < m->len; i++) { if (strcmp(m->entries[i].key, k) == 0) { free(m->entries[i].key); m->entries[i] = m->entries[--m->len]; return true; } }\n\
               return false;\n\
             }\n\
             typedef struct { char **items; size_t len; size_t cap; } velox_hashset;\n\
             static velox_hashset *velox_hs_new(void) { velox_hashset *s = (velox_hashset*)calloc(1, sizeof(velox_hashset)); if (!s) { fprintf(stderr, \"Velox runtime error: out of memory\\n\"); exit(EXIT_FAILURE); } return s; }\n\
             static bool velox_hs_contains(velox_hashset *s, const char *v) {\n\
               for (size_t i = 0; i < s->len; i++) { if (strcmp(s->items[i], v) == 0) return true; }\n\
               return false;\n\
             }\n\
             static bool velox_hs_insert(velox_hashset *s, const char *v) {\n\
               if (velox_hs_contains(s, v)) return false;\n\
               if (s->len == s->cap) { size_t next = s->cap ? s->cap * 2 : 8; char **ni = (char**)realloc(s->items, next * sizeof(char*)); if (!ni) { fprintf(stderr, \"Velox runtime error: out of memory\\n\"); exit(EXIT_FAILURE); } s->items = ni; s->cap = next; }\n\
               s->items[s->len++] = velox_strdup(v); return true;\n\
             }\n\
             static bool velox_hs_remove(velox_hashset *s, const char *v) {\n\
               for (size_t i = 0; i < s->len; i++) { if (strcmp(s->items[i], v) == 0) { free(s->items[i]); s->items[i] = s->items[--s->len]; return true; } }\n\
               return false;\n\
             }\n\n",
        );
        self.out.push_str(
            r#"
#include <string.h>

static void velox_runtime_fail(const char *message) {
    fprintf(stderr, "Velox runtime error: %s\n", message);
    exit(EXIT_FAILURE);
}

static velox_str velox_read_file(velox_str path) {
    FILE *file = fopen(path, "rb");
    if (!file) velox_runtime_fail("cannot open file for reading");
    if (fseek(file, 0, SEEK_END) != 0)
        velox_runtime_fail("cannot seek input file");
    long size = ftell(file);
    if (size < 0) velox_runtime_fail("cannot determine input file size");
    if (fseek(file, 0, SEEK_SET) != 0)
        velox_runtime_fail("cannot rewind input file");

    char *buffer = (char *)malloc((size_t)size + 1);
    if (!buffer) velox_runtime_fail("out of memory reading file");
    size_t count = fread(buffer, 1, (size_t)size, file);
    bool failed = count != (size_t)size || ferror(file);
    fclose(file);
    if (failed) velox_runtime_fail("failed to read input file");
    if (memchr(buffer, '\0', count))
        velox_runtime_fail("input file contains an embedded NUL byte");
    buffer[count] = '\0';
    return buffer;
}

static bool velox_write_file(velox_str path, velox_str content) {
    FILE *file = fopen(path, "wb");
    if (!file) return false;
    size_t length = strlen(content);
    size_t written = fwrite(content, 1, length, file);
    int close_result = fclose(file);
    return written == length && close_result == 0;
}

static int64_t velox_str_len(velox_str value) {
    return (int64_t)strlen(value);
}

static int64_t velox_str_byte_at(velox_str value, int64_t index) {
    size_t length = strlen(value);
    if (index < 0 || (uint64_t)index >= length)
        velox_runtime_fail("string byte index out of bounds");
    return (int64_t)(unsigned char)value[index];
}

static int64_t velox_str_byte_at_fast(velox_str value, int64_t index, int64_t length) {
    if (index < 0 || length < 0 || index >= length)
        velox_runtime_fail("string byte index out of bounds");
    return (int64_t)(unsigned char)value[index];
}

static velox_str velox_str_slice(velox_str value, int64_t start, int64_t end) {
    size_t length = strlen(value);
    if (start < 0 || end < start || (uint64_t)end > length)
        velox_runtime_fail("invalid string slice bounds");
    size_t count = (size_t)(end - start);
    char *result = (char *)malloc(count + 1);
    if (!result) velox_runtime_fail("out of memory slicing string");
    memcpy(result, value + start, count);
    result[count] = '\0';
    return result;
}

static velox_str velox_str_concat(velox_str left, velox_str right) {
    size_t a = strlen(left), b = strlen(right);
    if (a > SIZE_MAX - b - 1)
        velox_runtime_fail("string concatenation size overflow");
    char *result = (char *)malloc(a + b + 1);
    if (!result) velox_runtime_fail("out of memory concatenating strings");
    memcpy(result, left, a);
    memcpy(result + a, right, b + 1);
    return result;
}

static bool velox_str_eq(velox_str left, velox_str right) {
    return strcmp(left, right) == 0;
}

typedef struct {
    int64_t *data;
    size_t len;
    size_t cap;
} velox_i64_list;

static velox_i64_list *velox_get_i64_list(int64_t handle) {
    velox_i64_list *list = (velox_i64_list *)(intptr_t)handle;
    if (!list) velox_runtime_fail("invalid integer list handle");
    return list;
}

static int64_t velox_list_i64_new(void) {
    velox_i64_list *list = (velox_i64_list *)calloc(1, sizeof(*list));
    if (!list) velox_runtime_fail("out of memory creating integer list");
    return (int64_t)(intptr_t)list;
}

static void velox_list_i64_push(int64_t handle, int64_t value) {
    velox_i64_list *list = velox_get_i64_list(handle);
    if (list->len == list->cap) {
        size_t next = list->cap ? list->cap * 2 : 8;
        if (next < list->cap || next > SIZE_MAX / sizeof(int64_t))
            velox_runtime_fail("integer list capacity overflow");
        int64_t *data = (int64_t *)realloc(list->data, next * sizeof(int64_t));
        if (!data) velox_runtime_fail("out of memory growing integer list");
        list->data = data;
        list->cap = next;
    }
    list->data[list->len++] = value;
}

static int64_t velox_list_i64_get(int64_t handle, int64_t index) {
    velox_i64_list *list = velox_get_i64_list(handle);
    if (index < 0 || (uint64_t)index >= list->len)
        velox_runtime_fail("integer list index out of bounds");
    return list->data[index];
}

static void velox_list_i64_set(int64_t handle, int64_t index, int64_t value) {
    velox_i64_list *list = velox_get_i64_list(handle);
    if (index < 0 || (uint64_t)index >= list->len)
        velox_runtime_fail("integer list index out of bounds");
    list->data[index] = value;
}

static int64_t velox_list_i64_len(int64_t handle) {
    velox_i64_list *list = velox_get_i64_list(handle);
    if (list->len > INT64_MAX)
        velox_runtime_fail("integer list length overflow");
    return (int64_t)list->len;
}

static int64_t velox_list_i64_pop(int64_t handle) {
    velox_i64_list *list = velox_get_i64_list(handle);
    if (list->len == 0)
        velox_runtime_fail("cannot pop from an empty integer list");
    return list->data[--list->len];
}

static bool velox_list_i64_contains(int64_t handle, int64_t value) {
    velox_i64_list *list = velox_get_i64_list(handle);
    for (size_t i = 0; i < list->len; ++i) {
        if (list->data[i] == value) return true;
    }
    return false;
}

static int64_t velox_list_i64_from_array(size_t count, const int64_t *values) {
    int64_t handle = velox_list_i64_new();
    for (size_t i = 0; i < count; ++i)
        velox_list_i64_push(handle, values[i]);
    return handle;
}

static int64_t velox_list_i64_remove(int64_t handle, int64_t index) {
    velox_i64_list *list = velox_get_i64_list(handle);
    if (index < 0 || (uint64_t)index >= list->len)
        velox_runtime_fail("list remove index out of bounds");
    int64_t val = list->data[index];
    for (size_t i = (size_t)index; i + 1 < list->len; ++i)
        list->data[i] = list->data[i + 1];
    list->len--;
    return val;
}

static void velox_list_i64_clear(int64_t handle) {
    velox_get_i64_list(handle)->len = 0;
}

static void velox_list_i64_reverse(int64_t handle) {
    velox_i64_list *list = velox_get_i64_list(handle);
    for (size_t i = 0, j = list->len; i + 1 < j; ++i, --j) {
        int64_t tmp = list->data[i];
        list->data[i] = list->data[j - 1];
        list->data[j - 1] = tmp;
    }
}

static void velox_list_i64_insert(int64_t handle, int64_t index, int64_t value) {
    velox_i64_list *list = velox_get_i64_list(handle);
    if (index < 0 || (uint64_t)index > list->len)
        velox_runtime_fail("list insert index out of bounds");
    velox_list_i64_push(handle, value);
    for (size_t i = list->len - 1; i > (size_t)index; --i)
        list->data[i] = list->data[i - 1];
    list->data[index] = value;
}

static int64_t velox_list_i64_slice(int64_t handle, int64_t start, int64_t end) {
    velox_i64_list *list = velox_get_i64_list(handle);
    if (start < 0 || end < start || (uint64_t)end > list->len)
        velox_runtime_fail("invalid list slice bounds");
    int64_t out = velox_list_i64_new();
    for (int64_t i = start; i < end; ++i)
        velox_list_i64_push(out, list->data[i]);
    return out;
}

static int velox_cmp_i64(const void *a, const void *b) {
    int64_t x = *(const int64_t *)a, y = *(const int64_t *)b;
    return (x > y) - (x < y);
}

static void velox_list_i64_sort(int64_t handle) {
    velox_i64_list *list = velox_get_i64_list(handle);
    if (list->len > 1) qsort(list->data, list->len, sizeof(int64_t), velox_cmp_i64);
}

typedef enum { VELOX_ANY_I64, VELOX_ANY_F64, VELOX_ANY_BOOL, VELOX_ANY_STR } velox_any_tag;
typedef struct {
    velox_any_tag tag;
    union { int64_t i; double f; bool b; velox_str s; } as;
} velox_any;

static velox_any velox_any_from_i64(int64_t v) { velox_any a; a.tag = VELOX_ANY_I64; a.as.i = v; return a; }
static velox_any velox_any_from_f64(double v) { velox_any a; a.tag = VELOX_ANY_F64; a.as.f = v; return a; }
static velox_any velox_any_from_bool(bool v) { velox_any a; a.tag = VELOX_ANY_BOOL; a.as.b = v; return a; }
static velox_any velox_any_from_str(velox_str v) { velox_any a; a.tag = VELOX_ANY_STR; a.as.s = v; return a; }

static bool velox_any_eq(velox_any a, velox_any b) {
    if (a.tag != b.tag) return false;
    switch (a.tag) {
        case VELOX_ANY_I64: return a.as.i == b.as.i;
        case VELOX_ANY_F64: return a.as.f == b.as.f;
        case VELOX_ANY_BOOL: return a.as.b == b.as.b;
        case VELOX_ANY_STR: return strcmp(a.as.s, b.as.s) == 0;
    }
    return false;
}

static void velox_any_print(velox_any v, const char *suffix) {
    switch (v.tag) {
        case VELOX_ANY_I64: printf("%lld%s", (long long)v.as.i, suffix); break;
        case VELOX_ANY_F64: printf("%.17g%s", v.as.f, suffix); break;
        case VELOX_ANY_BOOL: printf("%s%s", v.as.b ? "true" : "false", suffix); break;
        case VELOX_ANY_STR: printf("%s%s", v.as.s, suffix); break;
    }
}

#define VELOX_DEFINE_LIST(SUFFIX, ELEM_T, EQ_EXPR) \
typedef struct { ELEM_T *data; size_t len; size_t cap; } velox_##SUFFIX##_list; \
static velox_##SUFFIX##_list *velox_get_##SUFFIX##_list(int64_t handle) { \
    velox_##SUFFIX##_list *list = (velox_##SUFFIX##_list *)(intptr_t)handle; \
    if (!list) velox_runtime_fail("invalid list handle"); \
    return list; \
} \
static int64_t velox_list_##SUFFIX##_new(void) { \
    velox_##SUFFIX##_list *list = (velox_##SUFFIX##_list *)calloc(1, sizeof(*list)); \
    if (!list) velox_runtime_fail("out of memory creating list"); \
    return (int64_t)(intptr_t)list; \
} \
static void velox_list_##SUFFIX##_push(int64_t handle, ELEM_T value) { \
    velox_##SUFFIX##_list *list = velox_get_##SUFFIX##_list(handle); \
    if (list->len == list->cap) { \
        size_t next = list->cap ? list->cap * 2 : 8; \
        if (next < list->cap || next > SIZE_MAX / sizeof(ELEM_T)) velox_runtime_fail("list capacity overflow"); \
        ELEM_T *data = (ELEM_T *)realloc(list->data, next * sizeof(ELEM_T)); \
        if (!data) velox_runtime_fail("out of memory growing list"); \
        list->data = data; list->cap = next; \
    } \
    list->data[list->len++] = value; \
} \
static ELEM_T velox_list_##SUFFIX##_get(int64_t handle, int64_t index) { \
    velox_##SUFFIX##_list *list = velox_get_##SUFFIX##_list(handle); \
    if (index < 0 || (uint64_t)index >= list->len) velox_runtime_fail("list index out of bounds"); \
    return list->data[index]; \
} \
static void velox_list_##SUFFIX##_set(int64_t handle, int64_t index, ELEM_T value) { \
    velox_##SUFFIX##_list *list = velox_get_##SUFFIX##_list(handle); \
    if (index < 0 || (uint64_t)index >= list->len) velox_runtime_fail("list index out of bounds"); \
    list->data[index] = value; \
} \
static int64_t velox_list_##SUFFIX##_len(int64_t handle) { \
    return (int64_t)velox_get_##SUFFIX##_list(handle)->len; \
} \
static ELEM_T velox_list_##SUFFIX##_pop(int64_t handle) { \
    velox_##SUFFIX##_list *list = velox_get_##SUFFIX##_list(handle); \
    if (list->len == 0) velox_runtime_fail("cannot pop from an empty list"); \
    return list->data[--list->len]; \
} \
static bool velox_list_##SUFFIX##_contains(int64_t handle, ELEM_T value) { \
    velox_##SUFFIX##_list *list = velox_get_##SUFFIX##_list(handle); \
    for (size_t i = 0; i < list->len; ++i) { ELEM_T a = list->data[i]; ELEM_T b = value; if (EQ_EXPR) return true; } \
    return false; \
} \
static int64_t velox_list_##SUFFIX##_from_array(size_t count, const ELEM_T *values) { \
    int64_t handle = velox_list_##SUFFIX##_new(); \
    for (size_t i = 0; i < count; ++i) velox_list_##SUFFIX##_push(handle, values[i]); \
    return handle; \
} \
static ELEM_T velox_list_##SUFFIX##_remove(int64_t handle, int64_t index) { \
    velox_##SUFFIX##_list *list = velox_get_##SUFFIX##_list(handle); \
    if (index < 0 || (uint64_t)index >= list->len) velox_runtime_fail("list remove index out of bounds"); \
    ELEM_T val = list->data[index]; \
    for (size_t i = (size_t)index; i + 1 < list->len; ++i) list->data[i] = list->data[i + 1]; \
    list->len--; return val; \
} \
static void velox_list_##SUFFIX##_clear(int64_t handle) { velox_get_##SUFFIX##_list(handle)->len = 0; } \
static void velox_list_##SUFFIX##_reverse(int64_t handle) { \
    velox_##SUFFIX##_list *list = velox_get_##SUFFIX##_list(handle); \
    for (size_t i = 0, j = list->len; i + 1 < j; ++i, --j) { \
        ELEM_T tmp = list->data[i]; list->data[i] = list->data[j - 1]; list->data[j - 1] = tmp; \
    } \
} \
static void velox_list_##SUFFIX##_insert(int64_t handle, int64_t index, ELEM_T value) { \
    velox_##SUFFIX##_list *list = velox_get_##SUFFIX##_list(handle); \
    if (index < 0 || (uint64_t)index > list->len) velox_runtime_fail("list insert index out of bounds"); \
    velox_list_##SUFFIX##_push(handle, value); \
    for (size_t i = list->len - 1; i > (size_t)index; --i) list->data[i] = list->data[i - 1]; \
    list->data[index] = value; \
} \
static int64_t velox_list_##SUFFIX##_slice(int64_t handle, int64_t start, int64_t end) { \
    velox_##SUFFIX##_list *list = velox_get_##SUFFIX##_list(handle); \
    if (start < 0 || end < start || (uint64_t)end > list->len) velox_runtime_fail("invalid list slice bounds"); \
    int64_t out = velox_list_##SUFFIX##_new(); \
    for (int64_t i = start; i < end; ++i) velox_list_##SUFFIX##_push(out, list->data[i]); \
    return out; \
}

VELOX_DEFINE_LIST(f64, double, a == b)
VELOX_DEFINE_LIST(bool, bool, a == b)
VELOX_DEFINE_LIST(str, velox_str, strcmp(a, b) == 0)
VELOX_DEFINE_LIST(any, velox_any, velox_any_eq(a, b))

static int velox_cmp_f64(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}
static void velox_list_f64_sort(int64_t handle) {
    velox_f64_list *list = velox_get_f64_list(handle);
    if (list->len > 1) qsort(list->data, list->len, sizeof(double), velox_cmp_f64);
}
static int velox_cmp_bool(const void *a, const void *b) {
    bool x = *(const bool *)a, y = *(const bool *)b;
    return (int)x - (int)y;
}
static void velox_list_bool_sort(int64_t handle) {
    velox_bool_list *list = velox_get_bool_list(handle);
    if (list->len > 1) qsort(list->data, list->len, sizeof(bool), velox_cmp_bool);
}
static int velox_cmp_str(const void *a, const void *b) {
    return strcmp(*(const velox_str *)a, *(const velox_str *)b);
}
static void velox_list_str_sort(int64_t handle) {
    velox_str_list *list = velox_get_str_list(handle);
    if (list->len > 1) qsort(list->data, list->len, sizeof(velox_str), velox_cmp_str);
}
"#,
        );
        self.out.push_str(
            r#"
static void velox_i64_fail(const char *operation) {
    fprintf(stderr, "Velox runtime error: %s\n", operation);
    exit(EXIT_FAILURE);
}

static int64_t velox_i64_add(int64_t a, int64_t b) {
    int64_t result;
    if (__builtin_add_overflow(a, b, &result))
        velox_i64_fail("i64 addition overflow");
    return result;
}

static int64_t velox_i64_sub(int64_t a, int64_t b) {
    int64_t result;
    if (__builtin_sub_overflow(a, b, &result))
        velox_i64_fail("i64 subtraction overflow");
    return result;
}

static int64_t velox_i64_mul(int64_t a, int64_t b) {
    int64_t result;
    if (__builtin_mul_overflow(a, b, &result))
        velox_i64_fail("i64 multiplication overflow");
    return result;
}

static int64_t velox_i64_div(int64_t a, int64_t b) {
    if (b == 0) velox_i64_fail("i64 division by zero");
    if (a == INT64_MIN && b == -1)
        velox_i64_fail("i64 division overflow");
    return a / b;
}

static int64_t velox_i64_mod(int64_t a, int64_t b) {
    if (b == 0) velox_i64_fail("i64 modulo by zero");
    if (a == INT64_MIN && b == -1) return 0;
    return a % b;
}

static int64_t velox_i64_neg(int64_t a) {
    if (a == INT64_MIN) velox_i64_fail("i64 negation overflow");
    return -a;
}

static int64_t velox_i64_shl(int64_t a, int64_t b) {
    if (b < 0 || b >= 64) velox_i64_fail("invalid i64 shift count");
    return (int64_t)((uint64_t)a << (unsigned)b);
}

static int64_t velox_i64_shr(int64_t a, int64_t b) {
    if (b < 0 || b >= 64) velox_i64_fail("invalid i64 shift count");
    return a >> (unsigned)b;
}

"#,
        );
        if !p.python_imports.is_empty() {
            self.out
                .push_str("#define PY_SSIZE_T_CLEAN\n#include <Python.h>\n#include <stdlib.h>\n\n");
            self.out.push_str(
                r#"
static double velox_py_call_f64(const char *module_name,
                                const char *function_name,
                                int argc,
                                const char *arg_kinds,
                                double *argv_f,
                                int64_t *argv_i) {
    if (!Py_IsInitialized()) {
        Py_Initialize();
        PyEval_SaveThread();
    }
    PyGILState_STATE gil = PyGILState_Ensure();
    PyObject *module = PyImport_ImportModule(module_name);
    if (!module) {
        PyErr_Print();
        PyGILState_Release(gil);
        exit(EXIT_FAILURE);
    }
    PyObject *function = PyObject_GetAttrString(module, function_name);
    if (!function || !PyCallable_Check(function)) {
        PyErr_Print();
        Py_XDECREF(function);
        Py_DECREF(module);
        PyGILState_Release(gil);
        exit(EXIT_FAILURE);
    }
    PyObject *args = PyTuple_New(argc);
    if (!args) {
        PyErr_Print();
        Py_DECREF(function);
        Py_DECREF(module);
        PyGILState_Release(gil);
        exit(EXIT_FAILURE);
    }
    for (int i = 0; i < argc; ++i) {
        PyObject *value = (arg_kinds && arg_kinds[i] == 'i')
            ? PyLong_FromLongLong((long long)argv_i[i])
            : PyFloat_FromDouble(argv_f[i]);
        if (!value) {
            PyErr_Print();
            Py_DECREF(args);
            Py_DECREF(function);
            Py_DECREF(module);
            PyGILState_Release(gil);
            exit(EXIT_FAILURE);
        }
        PyTuple_SET_ITEM(args, i, value);
    }
    PyObject *result = PyObject_CallObject(function, args);
    PyObject *number = result ? PyNumber_Float(result) : NULL;
    if (!number) {
        PyErr_Print();
        Py_XDECREF(result);
        Py_DECREF(args);
        Py_DECREF(function);
        Py_DECREF(module);
        PyGILState_Release(gil);
        exit(EXIT_FAILURE);
    }
    double value = PyFloat_AsDouble(number);
    if (PyErr_Occurred()) {
        PyErr_Print();
        Py_DECREF(number);
        Py_DECREF(result);
        Py_DECREF(args);
        Py_DECREF(function);
        Py_DECREF(module);
        PyGILState_Release(gil);
        exit(EXIT_FAILURE);
    }
    Py_DECREF(number);
    Py_DECREF(result);
    Py_DECREF(args);
    Py_DECREF(function);
    Py_DECREF(module);
    PyGILState_Release(gil);
    return value;
}

static const char *velox_py_call_str(const char *module_name,
                                     const char *function_name,
                                     int argc,
                                     const char *arg_kinds,
                                     double *argv_f,
                                     int64_t *argv_i) {
    if (!Py_IsInitialized()) {
        Py_Initialize();
        PyEval_SaveThread();
    }
    PyGILState_STATE gil = PyGILState_Ensure();
    PyObject *module = PyImport_ImportModule(module_name);
    if (!module) {
        PyErr_Print();
        PyGILState_Release(gil);
        exit(EXIT_FAILURE);
    }
    PyObject *function = PyObject_GetAttrString(module, function_name);
    if (!function || !PyCallable_Check(function)) {
        PyErr_Print();
        Py_XDECREF(function);
        Py_DECREF(module);
        PyGILState_Release(gil);
        exit(EXIT_FAILURE);
    }
    PyObject *args = PyTuple_New(argc);
    if (!args) {
        PyErr_Print();
        Py_DECREF(function);
        Py_DECREF(module);
        PyGILState_Release(gil);
        exit(EXIT_FAILURE);
    }
    for (int i = 0; i < argc; ++i) {
        PyObject *value = (arg_kinds && arg_kinds[i] == 'i')
            ? PyLong_FromLongLong((long long)argv_i[i])
            : PyFloat_FromDouble(argv_f[i]);
        if (!value) {
            PyErr_Print();
            Py_DECREF(args);
            Py_DECREF(function);
            Py_DECREF(module);
            PyGILState_Release(gil);
            exit(EXIT_FAILURE);
        }
        PyTuple_SET_ITEM(args, i, value);
    }
    PyObject *result = PyObject_CallObject(function, args);
    PyObject *text = result ? PyObject_Str(result) : NULL;
    const char *utf8 = text ? PyUnicode_AsUTF8(text) : NULL;
    if (!utf8) {
        PyErr_Print();
        Py_XDECREF(text);
        Py_XDECREF(result);
        Py_DECREF(args);
        Py_DECREF(function);
        Py_DECREF(module);
        PyGILState_Release(gil);
        exit(EXIT_FAILURE);
    }
    char *copy = strdup(utf8);
    if (!copy) {
        Py_DECREF(text);
        Py_DECREF(result);
        Py_DECREF(args);
        Py_DECREF(function);
        Py_DECREF(module);
        PyGILState_Release(gil);
        velox_panic("out of memory in velox_py_call_str");
    }
    Py_DECREF(text);
    Py_DECREF(result);
    Py_DECREF(args);
    Py_DECREF(function);
    Py_DECREF(module);
    PyGILState_Release(gil);
    return copy;
}
"#,
            );
        }
        // Register every struct and enum before generating definitions.
        for en in &p.enums {
            self.enum_defs.insert(en.name.clone(), en.clone());
        }
        for st in &p.structs {
            let fields = st
                .fields
                .iter()
                .map(|(n, t)| (n.clone(), t.clone()))
                .collect();
            self.struct_fields.insert(st.name.clone(), fields);
        }

        // Emit enum typedefs first
        for en in &p.enums {
            let cname = c_enum_name(&en.name);
            let has_payload = en.variants.iter().any(|v| !v.fields.is_empty());
            if !has_payload {
                self.out
                    .push_str(&format!("typedef struct {{ int tag; }} {};\n", cname));
            } else {
                self.out.push_str(&format!(
                    "typedef struct {} {{\n  int tag;\n  union {{\n",
                    cname
                ));
                for (vi, v) in en.variants.iter().enumerate() {
                    if !v.fields.is_empty() {
                        self.out.push_str("    struct { ");
                        for (fi, ft) in v.fields.iter().enumerate() {
                            self.out.push_str(&format!("{} f{}; ", c_ty(ft), fi));
                        }
                        self.out.push_str(&format!("}} v{};\n", vi));
                    }
                }
                self.out.push_str(&format!("  }} data;\n}} {};\n", cname));
            }
        }

        // Emit dependencies first: C requires complete by-value field types.
        // Emit structs, tuple typedefs, and option typedefs in topological dependency order
        let mut temp_fn_ret = HashMap::new();
        for f in &p.fns {
            temp_fn_ret.insert(f.name.clone(), f.ret.clone());
        }
        let composite_defs = collect_program_composites(p, &self.struct_fields, &temp_fn_ret);
        let mut emitted_structs = HashSet::new();
        let mut emitted_composites = HashSet::new();
        let mut remaining = p.structs.len() + composite_defs.len();

        while remaining > 0 {
            let mut progress = false;

            for st in &p.structs {
                if emitted_structs.contains(&st.name) {
                    continue;
                }
                if st
                    .fields
                    .iter()
                    .all(|(_, ty)| ty_deps_satisfied(ty, &emitted_structs, &emitted_composites))
                {
                    let c_name = c_struct_name(&st.name);
                    self.out
                        .push_str(&format!("typedef struct {} {{\n", c_name));
                    for (n, t) in &st.fields {
                        self.out
                            .push_str(&format!("  {} {};\n", c_ty(t), c_field_name(n)));
                    }
                    self.out.push_str(&format!("}} {};\n", c_name));
                    emitted_structs.insert(st.name.clone());
                    remaining -= 1;
                    progress = true;
                }
            }

            for cty in &composite_defs {
                let cname = match cty {
                    Ty::Task(inner) => task_c_name(inner),
                    _ => c_ty(cty),
                };
                if emitted_composites.contains(&cname) {
                    continue;
                }
                let ready = match cty {
                    Ty::Tuple(elems) => elems
                        .iter()
                        .all(|t| ty_deps_satisfied(t, &emitted_structs, &emitted_composites)),
                    Ty::Option(inner) => {
                        ty_deps_satisfied(inner, &emitted_structs, &emitted_composites)
                    }
                    Ty::Result(ok, err) => {
                        ty_deps_satisfied(ok, &emitted_structs, &emitted_composites)
                            && ty_deps_satisfied(err, &emitted_structs, &emitted_composites)
                    }
                    Ty::Union(variants) => variants
                        .iter()
                        .all(|t| ty_deps_satisfied(t, &emitted_structs, &emitted_composites)),
                    Ty::Task(inner) => {
                        **inner == Ty::Void
                            || ty_deps_satisfied(inner, &emitted_structs, &emitted_composites)
                    }
                    _ => true,
                };
                if ready {
                    match cty {
                        Ty::Tuple(elems) => {
                            self.out.push_str(&format!("typedef struct {} {{\n", cname));
                            for (i, t) in elems.iter().enumerate() {
                                self.out.push_str(&format!("  {} f{};\n", c_ty(t), i));
                            }
                            self.out.push_str(&format!("}} {};\n", cname));
                        }
                        Ty::Option(inner) => {
                            self.out.push_str(&format!(
                                "typedef struct {{ bool has_value; {} value; }} {};\n",
                                c_ty(inner),
                                cname
                            ));
                        }
                        Ty::Result(ok, err) => {
                            self.out.push_str(&format!(
                                "typedef struct {} {{\n  bool is_ok;\n  union {{\n",
                                cname
                            ));
                            if **ok != Ty::Void {
                                self.out.push_str(&format!("    {} ok_val;\n", c_ty(ok)));
                            }
                            if **err != Ty::Void {
                                self.out.push_str(&format!("    {} err_val;\n", c_ty(err)));
                            }
                            if **ok == Ty::Void && **err == Ty::Void {
                                self.out.push_str("    int _dummy;\n");
                            }
                            self.out.push_str(&format!("  }} data;\n}} {};\n", cname));
                        }
                        Ty::Union(variants) => {
                            self.out.push_str(&format!(
                                "typedef struct {} {{\n  int tag;\n  union {{\n",
                                cname
                            ));
                            for (i, v) in variants.iter().enumerate() {
                                if *v != Ty::Void {
                                    self.out.push_str(&format!("    {} v{};\n", c_ty(v), i));
                                }
                            }
                            self.out.push_str(&format!("  }} data;\n}} {};\n", cname));
                        }
                        Ty::Task(inner) => {
                            self.out.push_str(&format!(
                                "typedef struct {} {{\n  pthread_t tid;\n  _Atomic int joined;\n",
                                cname
                            ));
                            if **inner != Ty::Void {
                                self.out.push_str(&format!("  {} result;\n", c_ty(inner)));
                            }
                            self.out.push_str(&format!("}} {};\n", cname));
                        }
                        _ => {}
                    }
                    emitted_composites.insert(cname);
                    remaining -= 1;
                    progress = true;
                }
            }

            if !progress {
                return Err(
                    "E0308: Struct definitions contain a recursive value dependency".into(),
                );
            }
        }
        self.out.push('\n');

        // Register return types and parameter metadata
        for f in &p.fns {
            self.fn_ret.insert(f.name.clone(), f.ret.clone());
            let meta: Vec<(String, Ty, Option<Expr>)> = f
                .params
                .iter()
                .enumerate()
                .map(|(i, (pn, pt))| {
                    let def = f.default_params.get(i).and_then(|d| d.clone());
                    (pn.clone(), pt.clone(), def)
                })
                .collect();
            self.fn_defs.insert(f.name.clone(), meta);
        }
        for (name, ret) in [
            ("read_file", Ty::Str),
            ("write_file", Ty::Bool),
            ("str_len", Ty::I64),
            ("str_byte_at", Ty::I64),
            ("str_byte_at_fast", Ty::I64),
            ("str_slice", Ty::Str),
            ("str_concat", Ty::Str),
            ("str_eq", Ty::Bool),
            ("list_i64_new", Ty::I64),
            ("list_i64_push", Ty::Void),
            ("list_i64_get", Ty::I64),
            ("list_i64_set", Ty::Void),
            ("list_i64_len", Ty::I64),
        ] {
            self.fn_ret.insert(name.into(), ret);
        }

        // Emit forward declarations
        for f in &p.fns {
            if f.name == "main" || f.is_extern {
                continue;
            }
            let params: Vec<String> = f
                .params
                .iter()
                .map(|(n, t)| format!("{} {}", c_ty(t), c_var_name(n)))
                .collect();
            self.out.push_str(&format!(
                "{} {}({});\n",
                c_ty(&f.ret),
                self.c_fn_name(&f.name),
                params.join(", ")
            ));
        }
        self.out.push('\n');

        // Emit external C declarations
        for f in &p.fns {
            if !f.is_extern {
                continue;
            }
            let params: Vec<String> = f.params.iter().map(|(_, t)| c_ty(t).to_string()).collect();
            self.out.push_str(&format!(
                "extern {} {}({});\n",
                c_ty(&f.ret),
                f.name,
                params.join(", ")
            ));
        }
        self.out.push('\n');

        // Register and declare static globals
        self.static_ty.clear();
        for st in &p.statics {
            let st_ty = st.ty.clone().unwrap_or_else(|| self.expr_ty(&st.init));
            self.static_ty.insert(st.name.clone(), st_ty.clone());
            self.out.push_str(&format!(
                "static {} {};\n",
                c_ty(&st_ty),
                c_var_name(&st.name)
            ));
        }
        if !p.statics.is_empty() {
            self.out.push('\n');
        }

        self.out.push_str("/*__VELOX_HOISTED__*/\n");

        // Emit static initializer function (idempotent and auto-run on shared-library load)
        self.out.push_str(
            "static void __attribute__((constructor)) velox_init_statics(void) {\n  static int _velox_statics_ready = 0;\n  if (_velox_statics_ready) return;\n  _velox_statics_ready = 1;\n",
        );
        self.var_ty.clear();
        self.current_fn = "__velox_init_statics".into();
        for st in &p.statics {
            let st_ty = self.static_ty.get(&st.name).cloned().unwrap_or(Ty::I64);
            let init_c = self.coerce_expr(&st.init, &st_ty);
            self.out
                .push_str(&format!("  {} = {};\n", c_var_name(&st.name), init_c));
            self.var_ty.insert(st.name.clone(), st_ty);
        }
        self.out.push_str("}\n\n");

        // Emit function bodies
        for f in &p.fns {
            if f.is_extern {
                continue;
            }
            self.var_ty = self.static_ty.clone();
            self.defer_stack.clear();
            self.trace_stack.clear();
            self.loop_labels.clear();
            self.tx_stack.clear();
            self.in_spawn_ret = None;
            self.current_ensures = f.ensures.clone();
            self.current_fn = f.name.clone();
            for (pn, pt) in &f.params {
                self.var_ty.insert(pn.clone(), pt.clone());
            }
            if f.name == "main" {
                if test_mode {
                    self.out.push_str("static int velox_user_main(void) {\n");
                    self.out.push_str("  velox_init_statics();\n");
                } else {
                    self.out.push_str("int main(int argc, char **argv) {\n");
                    self.out
                        .push_str("  vx_cli_argc_val = argc; vx_cli_argv_val = argv;\n");
                    self.out.push_str("  velox_init_statics();\n");
                }
                if !p.python_imports.is_empty() {
                    self.out
                        .push_str("  Py_Initialize();\n  PyEval_SaveThread();\n");
                }
                for s in &f.body {
                    self.emit_stmt(s, 1);
                }
                self.emit_defers(1);
                self.out.push_str("  return 0;\n}\n");
            } else {
                let params: Vec<String> = f
                    .params
                    .iter()
                    .map(|(n, t)| format!("{} {}", c_ty(t), c_var_name(n)))
                    .collect();
                let fn_c_name = self.c_fn_name(&f.name);
                let use_memo = f.cached
                    && f.ret != Ty::Void
                    && (1..=2).contains(&f.params.len())
                    && f.params
                        .iter()
                        .all(|(_, t)| matches!(t, Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str));
                let impl_name = if use_memo {
                    format!("{}__uncached", fn_c_name)
                } else {
                    fn_c_name.clone()
                };
                if !self.protect && !f.origin.is_empty() {
                    self.out
                        .push_str(&format!("#line 1 \"{}\"\n", escape_c_string(&f.origin)));
                }
                self.out.push_str(&format!(
                    "{}{} {}({}) {{\n",
                    if use_memo { "static " } else { "" },
                    c_ty(&f.ret),
                    impl_name,
                    params.join(", ")
                ));
                for req in &f.requires {
                    let rc = self.expr(req);
                    let fn_esc = escape_c_string(&f.name);
                    self.out.push_str(&format!(
                        "  if (!({})) velox_panic(\"require contract failed in `{}`\");\n",
                        rc, fn_esc
                    ));
                }
                for s in &f.body {
                    self.emit_stmt(s, 1);
                }
                if f.ret == Ty::Void {
                    for ens in &f.ensures {
                        let ec = self.expr(ens);
                        let fn_esc = escape_c_string(&f.name);
                        self.out.push_str(&format!(
                            "  if (!({})) velox_panic(\"ensure contract failed in `{}`\");\n",
                            ec, fn_esc
                        ));
                    }
                    self.emit_defers(1);
                }
                self.out.push_str("}\n");
                if use_memo {
                    let ret_c = c_ty(&f.ret);
                    let mut statics = String::from(
                        "  static pthread_mutex_t _memo_mu = PTHREAD_MUTEX_INITIALIZER;\n  static int _init[256];\n",
                    );
                    let mut prep = String::from("  uint64_t _h = 14695981039346656037ULL;\n");
                    let mut eqs = Vec::new();
                    let mut stores = Vec::new();
                    let mut call_args = Vec::new();
                    for (j, (pn, pt)) in f.params.iter().enumerate() {
                        let p = c_var_name(pn);
                        call_args.push(p.clone());
                        match pt {
                            Ty::I64 => {
                                statics.push_str(&format!("  static int64_t _k{j}[256];\n"));
                                prep.push_str(&format!(
                                    "  _h = (_h ^ (uint64_t){p}) * 1099511628211ULL;\n"
                                ));
                                eqs.push(format!("(_k{j}[_idx] == {p})"));
                                stores.push(format!("_k{j}[_idx] = {p};"));
                            }
                            Ty::Bool => {
                                statics.push_str(&format!("  static bool _k{j}[256];\n"));
                                prep.push_str(&format!(
                                    "  _h = (_h ^ (uint64_t)({p} ? 1 : 0)) * 1099511628211ULL;\n"
                                ));
                                eqs.push(format!("(_k{j}[_idx] == {p})"));
                                stores.push(format!("_k{j}[_idx] = {p};"));
                            }
                            Ty::F64 => {
                                statics.push_str(&format!("  static uint64_t _k{j}[256];\n"));
                                prep.push_str(&format!(
                                    "  uint64_t _fb{j} = 0; memcpy(&_fb{j}, &{p}, sizeof(double));\n  _h = (_h ^ _fb{j}) * 1099511628211ULL;\n"
                                ));
                                eqs.push(format!("(_k{j}[_idx] == _fb{j})"));
                                stores.push(format!("_k{j}[_idx] = _fb{j};"));
                            }
                            Ty::Str => {
                                statics.push_str(&format!("  static char *_k{j}[256];\n"));
                                prep.push_str(&format!(
                                    "  if ({p}) {{ for (const unsigned char *_p = (const unsigned char *){p}; *_p; _p++) {{ _h = (_h ^ (uint64_t)(*_p)) * 1099511628211ULL; }} }}\n"
                                ));
                                eqs.push(format!(
                                    "(_k{j}[_idx] != NULL && {p} != NULL && strcmp(_k{j}[_idx], {p}) == 0)"
                                ));
                                stores.push(format!(
                                    "free(_k{j}[_idx]); if ({p}) {{ size_t _sl{j} = strlen({p}) + 1; _k{j}[_idx] = (char *)malloc(_sl{j}); if (_k{j}[_idx]) memcpy(_k{j}[_idx], {p}, _sl{j}); }} else {{ _k{j}[_idx] = NULL; }}"
                                ));
                            }
                            _ => {}
                        }
                    }
                    statics.push_str(&format!("  static {ret_c} _v[256];\n"));
                    let eq_cond = if eqs.is_empty() {
                        "1".to_string()
                    } else {
                        eqs.join(" && ")
                    };
                    let store_stmts = stores.join(" ");
                    let call_list = call_args.join(", ");
                    let sig = params.join(", ");
                    let (disk_load, disk_save) = if f.memo_disk {
                        let fn_esc = escape_c_string(&f.name);
                        match f.ret {
                            Ty::I64 => (
                                format!(
                                    "  char _mpath[256]; snprintf(_mpath, sizeof(_mpath), \"/tmp/velox_memo_{fn_esc}_%016llx.val\", (unsigned long long)_h);\n  FILE *_mf = velox_memo_fresh(_mpath) ? fopen(_mpath, \"rb\") : NULL; if (_mf) {{ long long _dv = 0; if (fscanf(_mf, \"%lld\", &_dv) == 1) {{ fclose(_mf); _init[_idx] = 1; {store_stmts} _v[_idx] = (int64_t)_dv; pthread_mutex_unlock(&_memo_mu); return _v[_idx]; }} fclose(_mf); }}\n"
                                ),
                                "  FILE *_ms = fopen(_mpath, \"wb\"); if (_ms) { fprintf(_ms, \"%lld\\n\", (long long)_res); fclose(_ms); }\n".to_string(),
                            ),
                            Ty::F64 => (
                                format!(
                                    "  char _mpath[256]; snprintf(_mpath, sizeof(_mpath), \"/tmp/velox_memo_{fn_esc}_%016llx.val\", (unsigned long long)_h);\n  FILE *_mf = velox_memo_fresh(_mpath) ? fopen(_mpath, \"rb\") : NULL; if (_mf) {{ double _dv = 0.0; if (fscanf(_mf, \"%lf\", &_dv) == 1) {{ fclose(_mf); _init[_idx] = 1; {store_stmts} _v[_idx] = _dv; pthread_mutex_unlock(&_memo_mu); return _v[_idx]; }} fclose(_mf); }}\n"
                                ),
                                "  FILE *_ms = fopen(_mpath, \"wb\"); if (_ms) { fprintf(_ms, \"%.17g\\n\", _res); fclose(_ms); }\n".to_string(),
                            ),
                            Ty::Bool => (
                                format!(
                                    "  char _mpath[256]; snprintf(_mpath, sizeof(_mpath), \"/tmp/velox_memo_{fn_esc}_%016llx.val\", (unsigned long long)_h);\n  FILE *_mf = velox_memo_fresh(_mpath) ? fopen(_mpath, \"rb\") : NULL; if (_mf) {{ int _dv = 0; if (fscanf(_mf, \"%d\", &_dv) == 1) {{ fclose(_mf); _init[_idx] = 1; {store_stmts} _v[_idx] = (_dv != 0); pthread_mutex_unlock(&_memo_mu); return _v[_idx]; }} fclose(_mf); }}\n"
                                ),
                                "  FILE *_ms = fopen(_mpath, \"wb\"); if (_ms) { fprintf(_ms, \"%d\\n\", _res ? 1 : 0); fclose(_ms); }\n".to_string(),
                            ),
                            Ty::Str => (
                                format!(
                                    "  char _mpath[256]; snprintf(_mpath, sizeof(_mpath), \"/tmp/velox_memo_{fn_esc}_%016llx.val\", (unsigned long long)_h);\n  FILE *_mf = velox_memo_fresh(_mpath) ? fopen(_mpath, \"rb\") : NULL; if (_mf) {{ if (fseek(_mf, 0, SEEK_END) == 0) {{ long _msz = ftell(_mf); if (_msz >= 0 && fseek(_mf, 0, SEEK_SET) == 0) {{ char *_mbuf = (char *)malloc((size_t)_msz + 1); if (_mbuf) {{ size_t _mn = fread(_mbuf, 1, (size_t)_msz, _mf); _mbuf[_mn] = '\\0'; fclose(_mf); _init[_idx] = 1; {store_stmts} _v[_idx] = _mbuf; pthread_mutex_unlock(&_memo_mu); return _v[_idx]; }} }} }} fclose(_mf); }}\n"
                                ),
                                "  FILE *_ms = fopen(_mpath, \"wb\"); if (_ms && _res) { fwrite(_res, 1, strlen(_res), _ms); fclose(_ms); } else if (_ms) { fclose(_ms); }\n".to_string(),
                            ),
                            _ => (String::new(), String::new()),
                        }
                    } else {
                        (String::new(), String::new())
                    };
                    self.out.push_str(&format!(
                        "{ret_c} {fn_c_name}({sig}) {{\n{statics}{prep}  uint64_t _idx = _h & 255ULL;\n  pthread_mutex_lock(&_memo_mu);\n  if (_init[_idx] && {eq_cond}) {{ {ret_c} _hit = _v[_idx]; pthread_mutex_unlock(&_memo_mu); return _hit; }}\n{disk_load}  pthread_mutex_unlock(&_memo_mu);\n  {ret_c} _res = {impl_name}({call_list});\n  pthread_mutex_lock(&_memo_mu);\n  _init[_idx] = 1; {store_stmts} _v[_idx] = _res;\n  pthread_mutex_unlock(&_memo_mu);\n{disk_save}  return _res;\n}}\n"
                    ));
                }
                if !f.is_extern
                    && f.vis == Vis::Export
                    && f.name != fn_c_name
                    && is_valid_c_ident(&f.name)
                {
                    let call_args: Vec<String> =
                        f.params.iter().map(|(pn, _)| c_var_name(pn)).collect();
                    let sig = params.join(", ");
                    if f.ret == Ty::Void {
                        self.out.push_str(&format!(
                            "void {}({}) {{ {}({}); }}\n",
                            f.name,
                            sig,
                            fn_c_name,
                            call_args.join(", ")
                        ));
                    } else {
                        self.out.push_str(&format!(
                            "{} {}({}) {{ return {}({}); }}\n",
                            c_ty(&f.ret),
                            f.name,
                            sig,
                            fn_c_name,
                            call_args.join(", ")
                        ));
                    }
                }
            }
        }
        if test_mode {
            for (idx, t) in p.tests.iter().enumerate() {
                self.var_ty = self.static_ty.clone();
                self.defer_stack.clear();
                self.trace_stack.clear();
                self.loop_labels.clear();
                self.tx_stack.clear();
                self.in_spawn_ret = None;
                self.current_ensures.clear();
                self.current_fn = format!("__velox_test_{}", idx);
                self.out
                    .push_str(&format!("static void velox_test_{}(void) {{\n", idx));
                for s in &t.body {
                    self.emit_stmt(s, 1);
                }
                self.emit_defers(1);
                self.out.push_str("}\n\n");
            }
            self.out.push_str("int main(void) {\n");
            self.out.push_str("  velox_init_statics();\n");
            if !p.python_imports.is_empty() {
                self.out
                    .push_str("  Py_Initialize();\n  PyEval_SaveThread();\n");
            }
            self.out.push_str("  int _passed = 0, _failed = 0;\n");
            for (idx, t) in p.tests.iter().enumerate() {
                let esc = escape_c_string(&t.name);
                self.out.push_str(&format!(
                    "  {{\n    fflush(stdout); fflush(stderr);\n    pid_t _pid = fork();\n    if (_pid == 0) {{\n      velox_test_{idx}();\n      fflush(stdout); fflush(stderr);\n      _exit(0);\n    }}\n    int _status = 0;\n    waitpid(_pid, &_status, 0);\n    if (WIFEXITED(_status) && WEXITSTATUS(_status) == 0) {{\n      printf(\"[PASS] %s\\n\", \"{esc}\");\n      _passed++;\n    }} else {{\n      printf(\"[FAIL] %s\\n\", \"{esc}\");\n      _failed++;\n    }}\n  }}\n",
                    idx = idx,
                    esc = esc
                ));
            }
            self.out.push_str(
                "  printf(\"Tests: %d passed, %d failed, %d total\\n\", _passed, _failed, _passed + _failed);\n  return _failed == 0 ? 0 : 1;\n}\n",
            );
        }

        if let Some(err) = self.error.take() {
            Err(err)
        } else {
            let final_out = self
                .out
                .replacen("/*__VELOX_HOISTED__*/\n", &self.hoisted_defs, 1);
            Ok(final_out)
        }
    }

    fn c_str_literal(&mut self, s: &str) -> String {
        if !self.protect {
            return format!("\"{}\"", escape_c_string(s));
        }
        let id = self.temp_counter;
        self.temp_counter += 1;
        let key: u8 = (0x5Au8).wrapping_add((id as u8).wrapping_mul(37u8));
        let mut bytes: Vec<u8> = s.as_bytes().to_vec();
        bytes.push(0);
        let enc: Vec<String> = bytes
            .iter()
            .enumerate()
            .map(|(i, b)| format!("0x{:02x}", b ^ key.wrapping_add(i as u8)))
            .collect();
        self.hoisted_defs.push_str(&format!(
            "static unsigned char _vx_sb_{id}[] = {{{}}};\nstatic _Atomic unsigned char _vx_ss_{id} = 0;\n",
            enc.join(", ")
        ));
        format!(
            "velox_dec_str(_vx_sb_{id}, {}, 0x{key:02x}, &_vx_ss_{id})",
            bytes.len()
        )
    }

    fn c_fn_name(&self, name: &str) -> String {
        if name == "main" || self.extern_fns.contains(name) {
            name.to_string()
        } else if self.protect {
            let mut h: u64 = 14695981039346656037;
            for b in name.bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(1099511628211);
            }
            format!("_vf_{:016x}", h)
        } else {
            mangle_c_name("vxf_", name)
        }
    }

    fn emit_defers(&mut self, ind: usize) {
        let defers: Vec<Vec<Stmt>> = self.defer_stack.iter().rev().cloned().collect();
        for block in defers {
            for s in &block {
                self.emit_stmt(s, ind);
            }
        }
    }

    fn emit_trace_ends(&mut self, ind: usize) {
        let pad = "  ".repeat(ind);
        for (label, start, count) in self.trace_stack.iter().rev() {
            self.out.push_str(&format!(
                "{}printf(\"[trace] %s: call %llu, %.3fms\\n\", {}, (unsigned long long){}, velox_now_ms() - {});\n",
                pad, label, count, start
            ));
        }
    }

    fn emit_stmt(&mut self, s: &Stmt, ind: usize) {
        let pad = "  ".repeat(ind);
        match s {
            Stmt::Let { name, ty, init, .. } => {
                let it = self.expr_ty(init);
                let t = ty.clone().unwrap_or(it.clone());
                self.var_ty.insert(name.clone(), t.clone());
                let ct = c_ty(&t);
                let e = self.coerce_expr(init, &t);
                self.out
                    .push_str(&format!("{}{} {} = {};\n", pad, ct, c_var_name(name), e));
            }
            Stmt::LetTuple { bindings, ty, init } => {
                let it = self.expr_ty(init);
                let t = ty.clone().unwrap_or(it.clone());
                let elem_tys = match t {
                    Ty::Tuple(ref elems) => elems.clone(),
                    _ => Vec::new(),
                };
                let tmp = format!("_vtup_{}", self.temp_counter);
                self.temp_counter += 1;
                let e = self.expr(init);
                self.out
                    .push_str(&format!("{}{} {} = {};\n", pad, c_ty(&t), tmp, e));
                for (i, ((name, _), elem_ty)) in bindings.iter().zip(elem_tys.iter()).enumerate() {
                    self.var_ty.insert(name.clone(), elem_ty.clone());
                    self.out.push_str(&format!(
                        "{}{} {} = {}.f{};\n",
                        pad,
                        c_ty(elem_ty),
                        c_var_name(name),
                        tmp,
                        i
                    ));
                }
            }
            Stmt::LetStruct {
                struct_name,
                fields,
                init,
            } => {
                let tmp = self.fresh_temp();
                let st_ty = Ty::Struct(struct_name.clone());
                let e = self.expr(init);
                self.out
                    .push_str(&format!("{}{} {} = {};\n", pad, c_ty(&st_ty), tmp, e));
                let sf = self
                    .struct_fields
                    .get(struct_name)
                    .cloned()
                    .unwrap_or_default();
                for (fname, bname, _) in fields {
                    let fty = sf.get(fname).cloned().unwrap_or(Ty::I64);
                    self.var_ty.insert(bname.clone(), fty.clone());
                    self.out.push_str(&format!(
                        "{}{} {} = {}.{};\n",
                        pad,
                        c_ty(&fty),
                        c_var_name(bname),
                        tmp,
                        c_field_name(fname)
                    ));
                }
            }
            Stmt::Assign(n, e) => {
                let target_ty = self.var_ty.get(n).cloned().unwrap_or(Ty::I64);
                let e = self.coerce_expr(e, &target_ty);
                self.out
                    .push_str(&format!("{}{} = {};\n", pad, c_var_name(n), e));
            }
            Stmt::DerefAssign(target, value) => {
                let inner_ty = match self.expr_ty(target) {
                    Ty::MutRef(inner) | Ty::Ref(inner) => *inner,
                    other => other,
                };
                let lhs = self.expr(target);
                let rhs = self.coerce_expr(value, &inner_ty);
                self.out
                    .push_str(&format!("{}*({}) = {};\n", pad, lhs, rhs));
            }
            Stmt::FieldAssign(target, value) => {
                let target_ty = self.expr_ty(target);
                let lhs = self.expr(target);
                let rhs = self.coerce_expr(value, &target_ty);
                self.out.push_str(&format!("{}{} = {};\n", pad, lhs, rhs));
            }
            Stmt::IndexAssign(base, index, value) => {
                let mut base_ty = self.expr_ty(base);
                let mut deref = false;
                while let Ty::Ref(inner) | Ty::MutRef(inner) = base_ty {
                    base_ty = *inner;
                    deref = true;
                }
                let elem_ty = match base_ty {
                    Ty::List(inner) => *inner,
                    _ => Ty::I64,
                };
                let sfx = list_suffix(&elem_ty);
                let b = if deref {
                    format!("(*({}))", self.expr(base))
                } else {
                    self.expr(base)
                };
                let i = self.expr(index);
                let v = self.coerce_expr(value, &elem_ty);
                self.out.push_str(&format!(
                    "{}velox_list_{}_set({}, {}, {});\n",
                    pad, sfx, b, i, v
                ));
            }
            Stmt::Return(e) => {
                if let Some(spawn_ret) = self.in_spawn_ret.clone() {
                    match e {
                        Some(e) => {
                            let ex = self.coerce_expr(e, &spawn_ret);
                            if spawn_ret != Ty::Void {
                                let tmp = self.fresh_temp();
                                self.out.push_str(&format!(
                                    "{}{} {} = {};\n",
                                    pad,
                                    c_ty(&spawn_ret),
                                    tmp,
                                    ex
                                ));
                                self.emit_defers(ind);
                                self.emit_trace_ends(ind);
                                self.out
                                    .push_str(&format!("{}_t->base.result = {};\n", pad, tmp));
                            } else {
                                self.out.push_str(&format!("{}(void)({});\n", pad, ex));
                                self.emit_defers(ind);
                                self.emit_trace_ends(ind);
                            }
                            self.out.push_str(&format!("{}return NULL;\n", pad));
                        }
                        None => {
                            self.emit_defers(ind);
                            self.emit_trace_ends(ind);
                            self.out.push_str(&format!("{}return NULL;\n", pad));
                        }
                    }
                } else {
                    match e {
                        Some(e) => {
                            let ret_ty = self
                                .fn_ret
                                .get(&self.current_fn)
                                .cloned()
                                .unwrap_or(Ty::Void);
                            let ex = self.coerce_expr(e, &ret_ty);
                            if self.defer_stack.is_empty()
                                && self.trace_stack.is_empty()
                                && self.current_ensures.is_empty()
                            {
                                self.out.push_str(&format!("{}return {};\n", pad, ex));
                            } else {
                                let tmp = self.fresh_temp();
                                self.out.push_str(&format!(
                                    "{}{} {} = {};\n",
                                    pad,
                                    c_ty(&ret_ty),
                                    tmp,
                                    ex
                                ));
                                if !self.current_ensures.is_empty() {
                                    let saved_res =
                                        self.var_ty.insert("result".into(), ret_ty.clone());
                                    let ensures = self.current_ensures.clone();
                                    self.out.push_str(&format!(
                                        "{}{{\n{}  {} {} = {};\n",
                                        pad,
                                        pad,
                                        c_ty(&ret_ty),
                                        c_var_name("result"),
                                        tmp
                                    ));
                                    let fn_esc = escape_c_string(&self.current_fn);
                                    for ens in &ensures {
                                        let ec = self.expr(ens);
                                        self.out.push_str(&format!(
                                            "{}  if (!({})) velox_panic(\"ensure contract failed in `{}`\");\n",
                                            pad, ec, fn_esc
                                        ));
                                    }
                                    self.out.push_str(&format!("{}}}\n", pad));
                                    if let Some(prev) = saved_res {
                                        self.var_ty.insert("result".into(), prev);
                                    } else {
                                        self.var_ty.remove("result");
                                    }
                                }
                                self.emit_defers(ind);
                                self.emit_trace_ends(ind);
                                self.out.push_str(&format!("{}return {};\n", pad, tmp));
                            }
                        }
                        None => {
                            if self.defer_stack.is_empty()
                                && self.trace_stack.is_empty()
                                && self.current_ensures.is_empty()
                            {
                                if self.current_fn == "main" {
                                    self.out.push_str(&format!("{}return 0;\n", pad));
                                } else {
                                    self.out.push_str(&format!("{}return;\n", pad));
                                }
                            } else {
                                if !self.current_ensures.is_empty() {
                                    let ensures = self.current_ensures.clone();
                                    let fn_esc = escape_c_string(&self.current_fn);
                                    for ens in &ensures {
                                        let ec = self.expr(ens);
                                        self.out.push_str(&format!(
                                "{}if (!({})) velox_panic(\"ensure contract failed in `{}`\");\n",
                                pad, ec, fn_esc
                            ));
                                    }
                                }
                                self.emit_defers(ind);
                                self.emit_trace_ends(ind);
                                if self.current_fn == "main" {
                                    self.out.push_str(&format!("{}return 0;\n", pad));
                                } else {
                                    self.out.push_str(&format!("{}return;\n", pad));
                                }
                            }
                        }
                    }
                }
            }
            Stmt::Break { label, value } => {
                let frame = if let Some(lbl) = label {
                    self.loop_labels
                        .iter()
                        .rev()
                        .find(|f| f.velox_label.as_ref() == Some(lbl))
                        .cloned()
                } else {
                    self.loop_labels.last().cloned()
                };
                if let Some(frame) = frame {
                    if let (Some(val), Some(rv)) = (value, &frame.res_var) {
                        let vx = self.expr(val);
                        self.out.push_str(&format!("{}{} = {};\n", pad, rv, vx));
                    }
                    if label.is_some() || frame.res_var.is_some() {
                        self.out
                            .push_str(&format!("{}goto {};\n", pad, frame.brk_c_label));
                    } else {
                        self.out.push_str(&format!("{}break;\n", pad));
                    }
                } else {
                    self.out.push_str(&format!("{}break;\n", pad));
                }
            }
            Stmt::Continue { label } => {
                if let Some(lbl) = label {
                    if let Some(frame) = self
                        .loop_labels
                        .iter()
                        .rev()
                        .find(|f| f.velox_label.as_ref() == Some(lbl))
                        .cloned()
                    {
                        self.out
                            .push_str(&format!("{}goto {};\n", pad, frame.cont_c_label));
                    } else {
                        self.out.push_str(&format!("{}continue;\n", pad));
                    }
                } else {
                    self.out.push_str(&format!("{}continue;\n", pad));
                }
            }
            Stmt::Labeled(label, inner) => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let cont_lbl = format!("_vlcont_{}", id);
                let brk_lbl = format!("_vlbrk_{}", id);
                match &**inner {
                    Stmt::While(c, b) => {
                        let cx = self.expr(c);
                        let saved = self.var_ty.clone();
                        self.loop_labels.push(CLoopFrame {
                            velox_label: Some(label.clone()),
                            cont_c_label: cont_lbl.clone(),
                            brk_c_label: brk_lbl.clone(),
                            res_var: None,
                        });
                        self.out.push_str(&format!(
                            "{}while ({}) {{\n",
                            pad,
                            strip_outer_parens(&cx)
                        ));
                        if self.in_timeout {
                            self.out
                                .push_str(&format!("{}  pthread_testcancel();\n", pad));
                        }
                        for st in b {
                            self.emit_stmt(st, ind + 1);
                        }
                        self.out.push_str(&format!("{}{}:;\n", pad, cont_lbl));
                        self.out.push_str(&format!("{}}}\n", pad));
                        self.out.push_str(&format!("{}{}:;\n", pad, brk_lbl));
                        self.loop_labels.pop();
                        self.var_ty = saved;
                    }
                    Stmt::For {
                        var,
                        start,
                        end,
                        inclusive,
                        body,
                    } => {
                        let s_c = self.expr(start);
                        let e_c = self.expr(end);
                        let saved = self.var_ty.clone();
                        self.var_ty.insert(var.clone(), Ty::I64);
                        self.loop_labels.push(CLoopFrame {
                            velox_label: Some(label.clone()),
                            cont_c_label: cont_lbl.clone(),
                            brk_c_label: brk_lbl.clone(),
                            res_var: None,
                        });
                        let op = if *inclusive { "<=" } else { "<" };
                        let cv = c_var_name(var);
                        let end_v = format!("_lfend_{}", id);
                        self.out.push_str(&format!(
                            "{}for (int64_t {} = {}, {} = ({}); {} {} {}; {}++) {{\n",
                            pad, cv, s_c, end_v, e_c, cv, op, end_v, cv
                        ));
                        if self.in_timeout {
                            self.out
                                .push_str(&format!("{}  pthread_testcancel();\n", pad));
                        }
                        for st in body {
                            self.emit_stmt(st, ind + 1);
                        }
                        self.out.push_str(&format!("{}{}:;\n", pad, cont_lbl));
                        self.out.push_str(&format!("{}}}\n", pad));
                        self.out.push_str(&format!("{}{}:;\n", pad, brk_lbl));
                        self.loop_labels.pop();
                        self.var_ty = saved;
                    }
                    Stmt::Repeat { count, body } => {
                        let nx = self.expr(count);
                        let saved = self.var_ty.clone();
                        let idx = format!("_lcnt_{}", id);
                        let max_v = format!("_lmax_{}", id);
                        self.loop_labels.push(CLoopFrame {
                            velox_label: Some(label.clone()),
                            cont_c_label: cont_lbl.clone(),
                            brk_c_label: brk_lbl.clone(),
                            res_var: None,
                        });
                        self.out.push_str(&format!(
                            "{}for (int64_t {} = 0, {} = ({}); {} < {}; {}++) {{\n",
                            pad, idx, max_v, nx, idx, max_v, idx
                        ));
                        if self.in_timeout {
                            self.out
                                .push_str(&format!("{}  pthread_testcancel();\n", pad));
                        }
                        for st in body {
                            self.emit_stmt(st, ind + 1);
                        }
                        self.out.push_str(&format!("{}{}:;\n", pad, cont_lbl));
                        self.out.push_str(&format!("{}}}\n", pad));
                        self.out.push_str(&format!("{}{}:;\n", pad, brk_lbl));
                        self.loop_labels.pop();
                        self.var_ty = saved;
                    }
                    Stmt::Batch {
                        var,
                        source,
                        size,
                        body,
                    } => {
                        let src_ty = self.expr_ty(source);
                        let elem_sfx = match &src_ty {
                            Ty::List(elem) => list_suffix(elem),
                            _ => "i64",
                        };
                        let src_e = self.expr(source);
                        let sz_e = self.expr(size);
                        let saved = self.var_ty.clone();
                        self.var_ty.insert(var.clone(), src_ty);
                        self.loop_labels.push(CLoopFrame {
                            velox_label: Some(label.clone()),
                            cont_c_label: cont_lbl.clone(),
                            brk_c_label: brk_lbl.clone(),
                            res_var: None,
                        });
                        let bsrc = format!("_lbsrc_{}", id);
                        let blen = format!("_lblen_{}", id);
                        let bsz = format!("_lbsz_{}", id);
                        let bi = format!("_lbi_{}", id);
                        let bend = format!("_lbend_{}", id);
                        self.out.push_str(&format!(
                            "{}{{\n{}  int64_t {} = {};\n{}  int64_t {} = velox_list_{}_len({});\n{}  int64_t {} = ({});\n{}  if ({} <= 0) velox_panic(\"batch size must be > 0\");\n{}  for (int64_t {} = 0, {} = 0; {} < {}; {} = {}) {{\n{}    {} = ({} >= {} - {}) ? {} : ({} + {});\n{}    int64_t {} = velox_list_{}_slice({}, {}, {});\n",
                            pad,
                            pad, bsrc, src_e,
                            pad, blen, elem_sfx, bsrc,
                            pad, bsz, sz_e,
                            pad, bsz,
                            pad, bi, bend, bi, blen, bi, bend,
                            pad, bend, bsz, blen, bi, blen, bi, bsz,
                            pad, c_var_name(var), elem_sfx, bsrc, bi, bend
                        ));
                        if self.in_timeout {
                            self.out
                                .push_str(&format!("{}    pthread_testcancel();\n", pad));
                        }
                        for st in body {
                            self.emit_stmt(st, ind + 2);
                        }
                        self.out.push_str(&format!(
                            "{}  {}:;\n{}  }}\n{}  {}:;\n{}}}\n",
                            pad, cont_lbl, pad, pad, brk_lbl, pad
                        ));
                        self.loop_labels.pop();
                        self.var_ty = saved;
                    }
                    _ => self.emit_stmt(inner, ind),
                }
            }
            Stmt::Defer(stmts) => {
                self.defer_stack.push(stmts.clone());
            }
            Stmt::Repeat { count, body } => {
                let n = self.expr(count);
                let saved = self.var_ty.clone();
                let id = self.temp_counter;
                self.temp_counter += 1;
                let idx = format!("_rep_{}", id);
                let max_v = format!("_rep_max_{}", id);
                self.loop_labels.push(CLoopFrame {
                    velox_label: None,
                    cont_c_label: format!("_vlcont_{}", id),
                    brk_c_label: format!("_vlbrk_{}", id),
                    res_var: None,
                });
                self.out.push_str(&format!(
                    "{}for (int64_t {} = 0, {} = ({}); {} < {}; {}++) {{\n",
                    pad, idx, max_v, n, idx, max_v, idx
                ));
                if self.in_timeout {
                    self.out
                        .push_str(&format!("{}  pthread_testcancel();\n", pad));
                }
                for st in body {
                    self.emit_stmt(st, ind + 1);
                }
                self.out.push_str(&format!("{}}}\n", pad));
                self.loop_labels.pop();
                self.var_ty = saved;
            }
            Stmt::Bench { label, body } => {
                let lbl = self.expr(label);
                let saved = self.var_ty.clone();
                let id = self.temp_counter;
                self.temp_counter += 1;
                let lvar = format!("_bench_lbl_{}", id);
                let t0 = format!("_bench_t0_{}", id);
                self.out.push_str(&format!(
                    "{}{{\n{}  velox_str {} = {};\n{}  double {} = velox_now_ms();\n",
                    pad, pad, lvar, lbl, pad, t0
                ));
                for st in body {
                    self.emit_stmt(st, ind + 1);
                }
                self.out.push_str(&format!(
                    "{}  printf(\"[bench] %s: %.3fms\\n\", {}, velox_now_ms() - {});\n{}}}\n",
                    pad, lvar, t0, pad
                ));
                self.var_ty = saved;
            }
            Stmt::Trace(body) => {
                let saved = self.var_ty.clone();
                let id = self.temp_counter;
                self.temp_counter += 1;
                let label = format!("\"{}\"", self.current_fn.replace('"', "\\\""));
                let lvar = format!("_trace_lbl_{}", id);
                let t0 = format!("_trace_t0_{}", id);
                let count = format!("_trace_calls_{}", id);
                let call_id = format!("_trace_call_{}", id);
                self.out.push_str(&format!(
                    "{}{{\n{}  static _Atomic uint64_t {} = 0;\n{}  uint64_t {} = atomic_fetch_add_explicit(&{}, 1, memory_order_relaxed) + 1;\n{}  velox_str {} = {};\n{}  double {} = velox_now_ms();\n",
                    pad, pad, count, pad, call_id, count, pad, lvar, label, pad, t0
                ));
                self.trace_stack
                    .push((lvar.clone(), t0.clone(), call_id.clone()));
                for st in body {
                    self.emit_stmt(st, ind + 1);
                }
                self.trace_stack.pop();
                self.out.push_str(&format!(
                    "{}  printf(\"[trace] %s: call %llu, %.3fms\\n\", {}, (unsigned long long){}, velox_now_ms() - {});\n{}}}\n",
                    pad, lvar, call_id, t0, pad
                ));
                self.var_ty = saved;
            }
            Stmt::Batch {
                var,
                source,
                size,
                body,
            } => {
                let src_ty = self.expr_ty(source);
                let elem_sfx = match &src_ty {
                    Ty::List(elem) => list_suffix(elem),
                    _ => "i64",
                };
                let src_e = self.expr(source);
                let sz_e = self.expr(size);
                let saved = self.var_ty.clone();
                self.var_ty.insert(var.clone(), src_ty);
                let id = self.temp_counter;
                self.temp_counter += 1;
                self.loop_labels.push(CLoopFrame {
                    velox_label: None,
                    cont_c_label: format!("_vlcont_{}", id),
                    brk_c_label: format!("_vlbrk_{}", id),
                    res_var: None,
                });
                let bsrc = format!("_bsrc_{}", id);
                let blen = format!("_blen_{}", id);
                let bsz = format!("_bsz_{}", id);
                let bi = format!("_bi_{}", id);
                let bend = format!("_bend_{}", id);
                self.out.push_str(&format!(
                    "{}{{\n{}  int64_t {} = {};\n{}  int64_t {} = velox_list_{}_len({});\n{}  int64_t {} = ({});\n{}  if ({} <= 0) velox_panic(\"batch size must be > 0\");\n{}  for (int64_t {} = 0; {} < {}; {} += {}) {{\n{}    int64_t {} = {} + {};\n{}    if ({} > {}) {} = {};\n{}    int64_t {} = velox_list_{}_slice({}, {}, {});\n",
                    pad,
                    pad, bsrc, src_e,
                    pad, blen, elem_sfx, bsrc,
                    pad, bsz, sz_e,
                    pad, bsz,
                    pad, bi, bi, blen, bi, bsz,
                    pad, bend, bi, bsz,
                    pad, bend, blen, bend, blen,
                    pad, c_var_name(var), elem_sfx, bsrc, bi, bend
                ));
                if self.in_timeout {
                    self.out
                        .push_str(&format!("{}    pthread_testcancel();\n", pad));
                }
                for st in body {
                    self.emit_stmt(st, ind + 2);
                }
                self.out.push_str(&format!("{}  }}\n{}}}\n", pad, pad));
                self.loop_labels.pop();
                self.var_ty = saved;
            }
            Stmt::TensorDecl { name, values, .. } => {
                let val_e = self.expr(values);
                self.var_ty
                    .insert(name.clone(), Ty::List(Box::new(Ty::F64)));
                self.out.push_str(&format!(
                    "{}int64_t {} = {};\n",
                    pad,
                    c_var_name(name),
                    val_e
                ));
            }
            Stmt::MatrixDecl { name, rows, .. } => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let mut flat = Vec::new();
                for row in rows {
                    for cell in row {
                        flat.push(self.expr(cell));
                    }
                }
                let arr = format!("_mat_init_{}", id);
                self.var_ty
                    .insert(name.clone(), Ty::List(Box::new(Ty::F64)));
                if flat.is_empty() {
                    self.out.push_str(&format!(
                        "{}int64_t {} = velox_list_f64_new();\n",
                        pad,
                        c_var_name(name)
                    ));
                } else {
                    self.out.push_str(&format!(
                        "{}double {}[] = {{ {} }};\n{}int64_t {} = velox_list_f64_from_array({}, {});\n",
                        pad,
                        arr,
                        flat.join(", "),
                        pad,
                        c_var_name(name),
                        flat.len(),
                        arr
                    ));
                }
            }
            Stmt::Sandbox(body) => {
                let saved = self.var_ty.clone();
                self.out.push_str(&format!("{}{{\n", pad));
                for st in body {
                    self.emit_stmt(st, ind + 1);
                }
                self.out.push_str(&format!("{}}}\n", pad));
                self.var_ty = saved;
            }
            Stmt::Require(cond) => {
                let c = self.expr(cond);
                self.out.push_str(&format!(
                    "{}if (!({})) velox_panic(\"require contract failed\");\n",
                    pad, c
                ));
            }
            Stmt::Ensure(cond) => {
                let c = self.expr(cond);
                self.out.push_str(&format!(
                    "{}if (!({})) velox_panic(\"ensure contract failed\");\n",
                    pad, c
                ));
            }
            Stmt::Invariant(cond) => {
                let c = self.expr(cond);
                self.out.push_str(&format!(
                    "{}if (!({})) velox_panic(\"invariant contract failed\");\n",
                    pad, c
                ));
            }
            Stmt::With {
                name,
                init,
                cleanup,
                body,
                ..
            } => {
                let it = self.expr_ty(init);
                let ic = self.expr(init);
                let saved = self.var_ty.clone();
                let id = self.temp_counter;
                self.temp_counter += 1;
                let cv = c_var_name(name);
                self.out.push_str(&format!("{}{{\n", pad));
                self.out
                    .push_str(&format!("{}  {} {} = {};\n", pad, c_ty(&it), cv, ic));
                self.var_ty.insert(name.clone(), it.clone());
                if !cleanup.is_empty() {
                    let mut free_vars = HashSet::new();
                    let mut bound = HashSet::new();
                    collect_free_vars_stmts(cleanup, &mut bound, &mut free_vars);
                    let mut captures: Vec<(String, Ty)> = free_vars
                        .into_iter()
                        .filter(|v| !self.static_ty.contains_key(v))
                        .filter_map(|v| self.var_ty.get(&v).cloned().map(|t| (v, t)))
                        .collect();
                    captures.sort_by(|a, b| a.0.cmp(&b.0));

                    let saved_out = std::mem::take(&mut self.out);
                    let saved_vars = self.var_ty.clone();
                    let saved_defers = std::mem::take(&mut self.defer_stack);
                    let saved_traces = std::mem::take(&mut self.trace_stack);
                    let saved_loops = std::mem::take(&mut self.loop_labels);
                    let saved_tx = std::mem::take(&mut self.tx_stack);
                    let saved_spawn = self.in_spawn_ret.take();
                    let saved_ensures = std::mem::take(&mut self.current_ensures);
                    let saved_fn =
                        std::mem::replace(&mut self.current_fn, format!("__velox_with_{}", id));
                    for st in cleanup {
                        self.emit_stmt(st, 1);
                    }
                    let cleanup_body = std::mem::replace(&mut self.out, saved_out);
                    self.var_ty = saved_vars;
                    self.defer_stack = saved_defers;
                    self.trace_stack = saved_traces;
                    self.loop_labels = saved_loops;
                    self.tx_stack = saved_tx;
                    self.in_spawn_ret = saved_spawn;
                    self.current_ensures = saved_ensures;
                    self.current_fn = saved_fn;

                    let mut def = String::from("typedef struct {\n  int _active;\n");
                    for (vn, vt) in &captures {
                        def.push_str(&format!("  {} *{};\n", c_ty(vt), c_var_name(vn)));
                    }
                    def.push_str(&format!("}} velox_with_ctx_{id};\n", id = id));
                    def.push_str(&format!(
                        "static void velox_with_cleanup_{id}(velox_with_ctx_{id} *_wctx) {{\n  if (!_wctx || !_wctx->_active) return;\n",
                        id = id
                    ));
                    for (vn, _) in &captures {
                        let c_cap = c_var_name(vn);
                        def.push_str(&format!(
                            "#define {c_cap} (*_wctx->{c_cap})\n",
                            c_cap = c_cap
                        ));
                    }
                    def.push_str(&cleanup_body);
                    for (vn, _) in &captures {
                        let c_cap = c_var_name(vn);
                        def.push_str(&format!("#undef {c_cap}\n", c_cap = c_cap));
                    }
                    def.push_str("}\n");
                    self.hoisted_defs.push_str(&def);

                    self.out.push_str(&format!(
                        "{}  velox_with_ctx_{id} _wg_{id} __attribute__((cleanup(velox_with_cleanup_{id})));\n{}  _wg_{id}._active = 1;\n",
                        pad, pad, id = id
                    ));
                    for (vn, _) in &captures {
                        let c_cap = c_var_name(vn);
                        self.out.push_str(&format!(
                            "{}  _wg_{id}.{c_cap} = &{c_cap};\n",
                            pad,
                            id = id,
                            c_cap = c_cap
                        ));
                    }
                }
                for st in body {
                    self.emit_stmt(st, ind + 1);
                }
                self.out.push_str(&format!("{}}}\n", pad));
                self.var_ty = saved;
            }
            Stmt::ForeignBlock {
                lang,
                env_args,
                timeout_ms,
                code,
            } => {
                let json_setup = self.emit_foreign_input_json(env_args, "_fjin");
                let wrapped = wrap_foreign_code(lang, env_args, code);
                let code_c = self.c_str_literal(&wrapped);
                let lang_c = self.c_str_literal(lang);
                let t_expr = timeout_ms
                    .as_ref()
                    .map(|e| self.expr(e))
                    .unwrap_or_else(|| "0".to_string());
                let inherit = if self.foreign_inherit_env {
                    "true"
                } else {
                    "false"
                };
                self.out.push_str(&format!(
                    "{}{{ {json_setup} char *_ferr = NULL; bool _fok = velox_foreign_run({lang_c}, {code_c}, _fjin.data, false, {inherit}, (int64_t)({t_expr}), NULL, NULL, &_ferr); free(_fjin.data); if (!_fok) {{ velox_panic(_ferr ? _ferr : \"foreign block failed\"); }} }}\n",
                    pad,
                    json_setup = json_setup,
                    lang_c = lang_c,
                    code_c = code_c,
                    inherit = inherit,
                    t_expr = t_expr,
                ));
            }
            Stmt::Guard { cond, else_body } => {
                let cx = self.expr(cond);
                let saved = self.var_ty.clone();
                self.out.push_str(&format!("{}if (!({})) {{\n", pad, cx));
                for st in else_body {
                    self.emit_stmt(st, ind + 1);
                }
                self.out.push_str(&format!("{}}}\n", pad));
                self.var_ty = saved;
            }
            Stmt::If(c, t, e) => {
                let cx = self.expr(c);
                let cx = strip_outer_parens(&cx);
                let saved = self.var_ty.clone();

                self.out.push_str(&format!("{}if ({}) {{\n", pad, cx));
                for s in t {
                    self.emit_stmt(s, ind + 1);
                }
                self.var_ty = saved.clone();

                self.out.push_str(&format!("{}}}", pad));
                if !e.is_empty() {
                    self.out.push_str(" else {\n");
                    for s in e {
                        self.emit_stmt(s, ind + 1);
                    }
                    self.out.push_str(&format!("{}}}\n", pad));
                } else {
                    self.out.push('\n');
                }
                self.var_ty = saved;
            }
            Stmt::While(c, b) => {
                let cx = self.expr(c);
                let saved = self.var_ty.clone();
                let id = self.temp_counter;
                self.temp_counter += 1;
                self.loop_labels.push(CLoopFrame {
                    velox_label: None,
                    cont_c_label: format!("_vlcont_{}", id),
                    brk_c_label: format!("_vlbrk_{}", id),
                    res_var: None,
                });
                self.out
                    .push_str(&format!("{}while ({}) {{\n", pad, strip_outer_parens(&cx)));
                if self.in_timeout {
                    self.out
                        .push_str(&format!("{}  pthread_testcancel();\n", pad));
                }
                for s in b {
                    self.emit_stmt(s, ind + 1);
                }
                self.out.push_str(&format!("{}}}\n", pad));
                self.loop_labels.pop();
                self.var_ty = saved;
            }
            Stmt::Expr(e) => {
                let ex = self.expr(e);
                self.out.push_str(&format!("{}{};\n", pad, ex));
            }
            Stmt::For {
                var,
                start,
                end,
                inclusive,
                body,
            } => self.emit_for(var, start, end, *inclusive, body, ind),
            Stmt::ForEach { var, iter, body } => {
                self.emit_for_each(var, iter, body, ind);
            }
            Stmt::ParallelFor {
                var,
                start,
                end,
                inclusive,
                body,
            } => {
                self.emit_parallel_for(var, start, end, *inclusive, body, ind);
            }
            Stmt::Lock { name, body } => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let mutex_name = if let Some(n) = name {
                    let m = mangle_c_name("velox_nlock_", n);
                    if self.named_locks.insert(m.clone()) {
                        self.hoisted_defs.push_str(&format!(
                            "static pthread_mutex_t {} = PTHREAD_MUTEX_INITIALIZER;\n",
                            m
                        ));
                    }
                    m
                } else {
                    "velox_global_lock".to_string()
                };
                let saved = self.var_ty.clone();
                self.out.push_str(&format!("{}{{\n", pad));
                self.out
                    .push_str(&format!("{}  pthread_mutex_lock(&{});\n", pad, mutex_name));
                self.out.push_str(&format!(
                    "{}  pthread_mutex_t *_lk_{} __attribute__((cleanup(velox_unlock_mutex))) = &{};\n",
                    pad, id, mutex_name
                ));
                self.out.push_str(&format!("{}  (void)_lk_{};\n", pad, id));
                for st in body {
                    self.emit_stmt(st, ind + 1);
                }
                self.out.push_str(&format!("{}}}\n", pad));
                self.var_ty = saved;
            }
            Stmt::Once(body) => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let saved = self.var_ty.clone();
                self.out.push_str(&format!("{}{{\n", pad));
                self.out.push_str(&format!(
                    "{}  static pthread_mutex_t _om_{id} = PTHREAD_MUTEX_INITIALIZER;\n{}  static int _od_{id} = 0;\n{}  pthread_mutex_lock(&_om_{id});\n{}  pthread_mutex_t *_og_{id} __attribute__((cleanup(velox_unlock_mutex))) = &_om_{id};\n{}  (void)_og_{id};\n{}  if (!_od_{id}) {{\n{}    _od_{id} = 1;\n",
                    pad, pad, pad, pad, pad, pad, pad,
                    id = id
                ));
                for st in body {
                    self.emit_stmt(st, ind + 2);
                }
                self.out.push_str(&format!("{}  }}\n{}}}\n", pad, pad));
                self.var_ty = saved;
            }
            Stmt::Checkpoint { path, every, body } => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let every_c = every
                    .as_ref()
                    .map(|e| self.expr(e))
                    .unwrap_or_else(|| "1".into());
                let path_esc = escape_c_string(path);
                let tmp_esc = escape_c_string(&format!("{path}.tmp"));
                self.out.push_str(&format!(
                    "{pad}{{\n{pad}  static _Atomic int64_t _ckpt_iter_{id} = 0;\n{pad}  int64_t _ckpt_cur_{id} = atomic_fetch_add(&_ckpt_iter_{id}, 1) + 1;\n{pad}  int64_t _ckpt_ev_{id} = ({every_c});\n{pad}  if (_ckpt_ev_{id} > 0 && (_ckpt_cur_{id} % _ckpt_ev_{id}) == 0) {{\n{pad}    FILE *_cf_{id} = fopen(\"{tmp_esc}\", \"wb\");\n{pad}    if (_cf_{id}) {{\n{pad}      fprintf(_cf_{id}, \"{{\\\"iter\\\":%lld,\\\"ts\\\":%lld}}\\n\", (long long)_ckpt_cur_{id}, (long long)time(NULL));\n{pad}      fclose(_cf_{id});\n{pad}      rename(\"{tmp_esc}\", \"{path_esc}\");\n{pad}    }}\n{pad}  }}\n",
                ));
                let saved = self.var_ty.clone();
                for s in body {
                    self.emit_stmt(s, ind + 1);
                }
                self.var_ty = saved;
                self.out.push_str(&format!("{pad}}}\n"));
            }
            Stmt::Budget {
                time_ms,
                mem_mb,
                body,
                else_body,
            } => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let ms_c = self.expr(time_ms);
                let mem_c = mem_mb.as_ref().map(|e| self.expr(e));
                self.out.push_str(&format!(
                    "{pad}{{\n{pad}  struct timespec _bt0_{id}; clock_gettime(CLOCK_MONOTONIC, &_bt0_{id});\n{pad}  int64_t _blim_{id} = ({ms_c});\n{pad}  int _bexceeded_{id} = 0;\n",
                ));
                if let Some(mc) = &mem_c {
                    self.out.push_str(&format!(
                        "{pad}  int64_t _bmem_lim_{id} = ({mc});\n{pad}  if (_bmem_lim_{id} > 0 && velox_rss_mb() > _bmem_lim_{id}) _bexceeded_{id} = 1;\n",
                    ));
                }
                let saved = self.var_ty.clone();
                self.out
                    .push_str(&format!("{pad}  if (!_bexceeded_{id}) {{\n"));
                for s in body {
                    self.emit_stmt(s, ind + 2);
                }
                self.out.push_str(&format!(
                    "{pad}    struct timespec _bt1_{id}; clock_gettime(CLOCK_MONOTONIC, &_bt1_{id});\n{pad}    int64_t _belapsed_{id} = (int64_t)((_bt1_{id}.tv_sec - _bt0_{id}.tv_sec) * 1000LL + (_bt1_{id}.tv_nsec - _bt0_{id}.tv_nsec) / 1000000LL);\n{pad}    if (_blim_{id} > 0 && _belapsed_{id} > _blim_{id}) _bexceeded_{id} = 1;\n",
                ));
                if mem_c.is_some() {
                    self.out.push_str(&format!(
                        "{pad}    if (_bmem_lim_{id} > 0 && velox_rss_mb() > _bmem_lim_{id}) _bexceeded_{id} = 1;\n",
                    ));
                }
                self.out.push_str(&format!("{pad}  }}\n"));
                self.var_ty = saved.clone();
                if !else_body.is_empty() {
                    self.out
                        .push_str(&format!("{pad}  if (_bexceeded_{id}) {{\n"));
                    for s in else_body {
                        self.emit_stmt(s, ind + 2);
                    }
                    self.out.push_str(&format!("{pad}  }}\n"));
                }
                self.var_ty = saved;
                self.out.push_str(&format!("{pad}}}\n"));
            }
            Stmt::Timeout {
                ms,
                body,
                else_body,
            } => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let ms_c = self.expr(ms);
                let mut free_vars = HashSet::new();
                let mut bound = HashSet::new();
                collect_free_vars_stmts(body, &mut bound, &mut free_vars);
                let mut captures: Vec<(String, Ty)> = free_vars
                    .into_iter()
                    .filter(|v| !self.static_ty.contains_key(v))
                    .filter_map(|v| self.var_ty.get(&v).cloned().map(|t| (v, t)))
                    .collect();
                captures.sort_by(|a, b| a.0.cmp(&b.0));

                // Emit worker body into a temporary buffer
                let saved_out = std::mem::take(&mut self.out);
                let saved_vars = self.var_ty.clone();
                let saved_defers = std::mem::take(&mut self.defer_stack);
                let saved_traces = std::mem::take(&mut self.trace_stack);
                let saved_loops = std::mem::take(&mut self.loop_labels);
                let saved_tx = std::mem::take(&mut self.tx_stack);
                let saved_spawn = self.in_spawn_ret.take();
                let saved_timeout = self.in_timeout;
                self.in_spawn_ret = Some(Ty::Void);
                self.in_timeout = true;
                for st in body {
                    self.emit_stmt(st, 1);
                }
                let worker_body = std::mem::replace(&mut self.out, saved_out);
                self.var_ty = saved_vars;
                self.defer_stack = saved_defers;
                self.trace_stack = saved_traces;
                self.loop_labels = saved_loops;
                self.tx_stack = saved_tx;
                self.in_spawn_ret = saved_spawn;
                self.in_timeout = saved_timeout;

                // Hoist struct and worker function
                let mut def = String::from(
                    "typedef struct {\n  pthread_mutex_t mtx;\n  pthread_cond_t cond;\n  int done;\n",
                );
                for (vn, vt) in &captures {
                    def.push_str(&format!("  {} *{};\n", c_ty(vt), c_var_name(vn)));
                }
                def.push_str(&format!("}} velox_to_{id};\n", id = id));
                def.push_str(&format!(
                    "static void *velox_to_fn_{id}(void *_arg) {{\n  pthread_setcancelstate(PTHREAD_CANCEL_ENABLE, NULL);\n  pthread_setcanceltype(PTHREAD_CANCEL_DEFERRED, NULL);\n  velox_to_{id} *_ctx = (velox_to_{id}*)_arg;\n  (void)_ctx;\n",
                    id = id
                ));
                for (vn, _) in &captures {
                    let cv = c_var_name(vn);
                    def.push_str(&format!("#define {cv} (*_ctx->{cv})\n", cv = cv));
                }
                def.push_str(&worker_body);
                for (vn, _) in &captures {
                    let cv = c_var_name(vn);
                    def.push_str(&format!("#undef {cv}\n", cv = cv));
                }
                def.push_str(
                    "  pthread_mutex_lock(&_ctx->mtx);\n  _ctx->done = 1;\n  pthread_cond_signal(&_ctx->cond);\n  pthread_mutex_unlock(&_ctx->mtx);\n  return NULL;\n}\n",
                );
                self.hoisted_defs.push_str(&def);

                // Emit call site
                self.out.push_str(&format!(
                    "{pad}{{\n{pad}  int64_t _toms_{id} = {ms_c};\n{pad}  velox_to_{id} _to_{id};\n{pad}  memset(&_to_{id}, 0, sizeof(_to_{id}));\n{pad}  pthread_mutex_init(&_to_{id}.mtx, NULL);\n{pad}  pthread_cond_init(&_to_{id}.cond, NULL);\n",
                    pad = pad,
                    id = id,
                    ms_c = ms_c
                ));
                for (vn, _) in &captures {
                    let cv = c_var_name(vn);
                    self.out.push_str(&format!(
                        "{pad}  _to_{id}.{cv} = &{cv};\n",
                        pad = pad,
                        id = id,
                        cv = cv
                    ));
                }
                self.out.push_str(&format!(
                    "{pad}  pthread_t _totid_{id};\n{pad}  pthread_create(&_totid_{id}, NULL, velox_to_fn_{id}, &_to_{id});\n{pad}  struct timespec _ts_{id};\n{pad}  clock_gettime(CLOCK_REALTIME, &_ts_{id});\n{pad}  if (_toms_{id} > 0) {{\n{pad}    _ts_{id}.tv_sec += _toms_{id} / 1000;\n{pad}    _ts_{id}.tv_nsec += (_toms_{id} % 1000) * 1000000L;\n{pad}    if (_ts_{id}.tv_nsec >= 1000000000L) {{ _ts_{id}.tv_sec += 1; _ts_{id}.tv_nsec -= 1000000000L; }}\n{pad}  }}\n{pad}  pthread_mutex_lock(&_to_{id}.mtx);\n{pad}  while (!_to_{id}.done) {{\n{pad}    int _rc_{id} = pthread_cond_timedwait(&_to_{id}.cond, &_to_{id}.mtx, &_ts_{id});\n{pad}    if (_rc_{id} == ETIMEDOUT) break;\n{pad}  }}\n{pad}  int _timed_out_{id} = !_to_{id}.done;\n{pad}  pthread_mutex_unlock(&_to_{id}.mtx);\n{pad}  if (_timed_out_{id}) {{\n{pad}    pthread_cancel(_totid_{id});\n{pad}    pthread_join(_totid_{id}, NULL);\n{pad}  }} else {{\n{pad}    pthread_join(_totid_{id}, NULL);\n{pad}  }}\n{pad}  pthread_mutex_destroy(&_to_{id}.mtx);\n{pad}  pthread_cond_destroy(&_to_{id}.cond);\n",
                    pad = pad,
                    id = id
                ));
                if !else_body.is_empty() {
                    self.out.push_str(&format!(
                        "{pad}  if (_timed_out_{id}) {{\n",
                        pad = pad,
                        id = id
                    ));
                    let saved_else = self.var_ty.clone();
                    for st in else_body {
                        self.emit_stmt(st, ind + 2);
                    }
                    self.var_ty = saved_else;
                    self.out.push_str(&format!("{pad}  }}\n", pad = pad));
                }
                self.out.push_str(&format!("{pad}}}\n", pad = pad));
            }
            Stmt::Transaction { body, else_body } => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let mut mutated = HashSet::new();
                let mut bound = HashSet::new();
                collect_assigned_outer_vars(body, &mut bound, &mut mutated);
                let mut targets: Vec<(String, Ty)> = mutated
                    .into_iter()
                    .filter_map(|v| self.var_ty.get(&v).cloned().map(|t| (v, t)))
                    .collect();
                targets.sort_by(|a, b| a.0.cmp(&b.0));

                self.out.push_str(&format!("{pad}{{\n", pad = pad));
                let mut snapshots = Vec::new();
                for (idx, (vn, vt)) in targets.iter().enumerate() {
                    let cv = c_var_name(vn);
                    let snap = format!("_txs_{}_{}", id, idx);
                    self.out.push_str(&format!(
                        "{pad}  {} {} = {};\n",
                        c_ty(vt),
                        snap,
                        cv,
                        pad = pad
                    ));
                    snapshots.push((cv, snap));
                }
                let rb_flag = format!("_txrb_{}", id);
                let end_label = format!("_txend_{}", id);
                self.out.push_str(&format!(
                    "{pad}  int {rb} = 0;\n{pad}  (void){rb};\n",
                    pad = pad,
                    rb = rb_flag
                ));
                self.tx_stack.push(TxFrame {
                    snapshots,
                    end_label: end_label.clone(),
                    rb_flag: rb_flag.clone(),
                });
                let saved = self.var_ty.clone();
                for st in body {
                    self.emit_stmt(st, ind + 1);
                }
                self.var_ty = saved;
                self.tx_stack.pop();
                self.out
                    .push_str(&format!("{pad}  {lbl}:;\n", pad = pad, lbl = end_label));
                if !else_body.is_empty() {
                    self.out
                        .push_str(&format!("{pad}  if ({rb}) {{\n", pad = pad, rb = rb_flag));
                    let saved_else = self.var_ty.clone();
                    for st in else_body {
                        self.emit_stmt(st, ind + 2);
                    }
                    self.var_ty = saved_else;
                    self.out.push_str(&format!("{pad}  }}\n", pad = pad));
                }
                self.out.push_str(&format!("{pad}}}\n", pad = pad));
            }
            Stmt::Rollback => {
                if let Some(frame) = self.tx_stack.last().cloned() {
                    for (cv, snap) in &frame.snapshots {
                        self.out.push_str(&format!("{}{} = {};\n", pad, cv, snap));
                    }
                    self.out
                        .push_str(&format!("{}{} = 1;\n", pad, frame.rb_flag));
                    self.out
                        .push_str(&format!("{}goto {};\n", pad, frame.end_label));
                }
            }
        }
    }

    fn fresh_temp(&mut self) -> String {
        loop {
            let name = format!("velox_internal_loop_end_{}", self.temp_counter);
            self.temp_counter += 1;

            if !self.var_ty.contains_key(&name)
                && !self.fn_ret.contains_key(&name)
                && !self.struct_fields.contains_key(&name)
            {
                return name;
            }
        }
    }

    fn emit_for(
        &mut self,
        var: &str,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        body: &[Stmt],
        ind: usize,
    ) {
        let pad = "  ".repeat(ind);
        let s = self.expr(start);
        let e = self.expr(end);
        let bound = self.fresh_temp();
        let c_var = c_var_name(var);
        let cmp = if inclusive { "<=" } else { "<" };
        let saved = self.var_ty.clone();
        let fid = self.temp_counter;
        self.temp_counter += 1;
        self.loop_labels.push(CLoopFrame {
            velox_label: None,
            cont_c_label: format!("_vlcont_{}", fid),
            brk_c_label: format!("_vlbrk_{}", fid),
            res_var: None,
        });

        self.var_ty.insert(var.to_string(), Ty::I64);

        // Isolate the generated temporary in its own C scope.
        self.out.push_str(&format!("{}{{\n", pad));
        self.out
            .push_str(&format!("{}  int64_t {} = {};\n", pad, bound, e));
        self.out.push_str(&format!(
            "{}  for (int64_t {v} = {s}; {v} {cmp} {e}; {v}++) {{\n",
            pad,
            v = c_var,
            s = s,
            cmp = cmp,
            e = bound
        ));

        if self.in_timeout {
            self.out
                .push_str(&format!("{}    pthread_testcancel();\n", pad));
        }
        for stmt in body {
            self.emit_stmt(stmt, ind + 2);
        }

        self.out.push_str(&format!("{}  }}\n", pad));
        self.out.push_str(&format!("{}}}\n", pad));
        self.loop_labels.pop();
        self.var_ty = saved;
    }

    fn emit_for_each(&mut self, var: &str, iter: &Expr, body: &[Stmt], ind: usize) {
        let pad = "  ".repeat(ind);
        let c_var = c_var_name(var);
        let saved = self.var_ty.clone();
        let iter_ty = self.expr_ty(iter);
        let fid = self.temp_counter;
        self.temp_counter += 1;
        self.loop_labels.push(CLoopFrame {
            velox_label: None,
            cont_c_label: format!("_vlcont_{}", fid),
            brk_c_label: format!("_vlbrk_{}", fid),
            res_var: None,
        });

        if iter_ty == Ty::Range {
            self.var_ty.insert(var.to_string(), Ty::I64);
            let rvar = self.fresh_temp();
            let rexpr = self.expr(iter);
            self.out.push_str(&format!("{}{{\n", pad));
            self.out
                .push_str(&format!("{}  velox_range {} = {};\n", pad, rvar, rexpr));
            self.out.push_str(&format!(
                "{}  for (int64_t {v} = {r}.start; {r}.inclusive ? ({v} <= {r}.end) : ({v} < {r}.end); {v}++) {{\n",
                pad,
                v = c_var,
                r = rvar
            ));
            if self.in_timeout {
                self.out
                    .push_str(&format!("{}    pthread_testcancel();\n", pad));
            }
            for stmt in body {
                self.emit_stmt(stmt, ind + 2);
            }
            self.out.push_str(&format!("{}  }}\n", pad));
            self.out.push_str(&format!("{}}}\n", pad));
            self.loop_labels.pop();
            self.var_ty = saved;
            return;
        }

        let elem_ty = match iter_ty {
            Ty::List(inner) => *inner,
            _ => Ty::I64,
        };
        let sfx = list_suffix(&elem_ty);
        self.var_ty.insert(var.to_string(), elem_ty.clone());

        let handle = self.fresh_temp();
        let length = self.fresh_temp();
        let index = self.fresh_temp();
        let array = self.expr(iter);

        self.out.push_str(&format!("{}{{\n", pad));
        self.out
            .push_str(&format!("{}  int64_t {} = {};\n", pad, handle, array));
        self.out.push_str(&format!(
            "{}  int64_t {} = velox_list_{}_len({});\n",
            pad, length, sfx, handle
        ));
        self.out.push_str(&format!(
            "{}  for (int64_t {} = 0; {} < {}; {}++) {{\n",
            pad, index, index, length, index
        ));
        self.out.push_str(&format!(
            "{}    {} {} = velox_list_{}_get({}, {});\n",
            pad,
            c_ty(&elem_ty),
            c_var,
            sfx,
            handle,
            index
        ));

        if self.in_timeout {
            self.out
                .push_str(&format!("{}    pthread_testcancel();\n", pad));
        }
        for stmt in body {
            self.emit_stmt(stmt, ind + 2);
        }

        self.out.push_str(&format!("{}  }}\n", pad));
        self.out.push_str(&format!("{}}}\n", pad));
        self.loop_labels.pop();
        self.var_ty = saved;
    }

    fn emit_parallel_for(
        &mut self,
        var: &str,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        body: &[Stmt],
        ind: usize,
    ) {
        let reductions = match analyze_parallel_body(body, var, &self.var_ty) {
            Ok(items) => items,
            Err(err) => {
                if self.error.is_none() {
                    self.error = Some(err);
                }
                return;
            }
        };

        let pad = "  ".repeat(ind);
        let s = self.expr(start);
        let e = self.expr(end);
        let bound = self.fresh_temp();
        let c_var = c_var_name(var);
        let reductions: Vec<String> = reductions.iter().map(|name| c_var_name(name)).collect();
        let saved = self.var_ty.clone();
        self.var_ty.insert(var.to_string(), Ty::I64);

        // Evaluate the range bound once, before entering the OpenMP loop.
        self.out.push_str(&format!("{}{{\n", pad));
        self.out
            .push_str(&format!("{}  int64_t {} = {};\n", pad, bound, e));

        if reductions.is_empty() {
            self.out
                .push_str(&format!("{}  #pragma omp parallel for\n", pad));
        } else {
            self.out.push_str(&format!(
                "{}  #pragma omp parallel for reduction(+: {})\n",
                pad,
                reductions.join(", ")
            ));
        }

        let cmp = if inclusive { "<=" } else { "<" };
        self.out.push_str(&format!(
            "{}  for (int64_t {v} = {s}; {v} {cmp} {e}; {v}++) {{\n",
            pad,
            v = c_var,
            s = s,
            cmp = cmp,
            e = bound
        ));

        for stmt in body {
            self.emit_stmt(stmt, ind + 2);
        }

        self.out.push_str(&format!("{}  }}\n", pad));
        self.out.push_str(&format!("{}}}\n", pad));
        self.var_ty = saved;
    }

    fn loop_break_ty(&self, stmts: &[Stmt]) -> Option<Ty> {
        for s in stmts {
            match s {
                Stmt::Break { value: Some(v), .. } => return Some(self.expr_ty(v)),
                Stmt::If(_, t, e) => {
                    if let Some(ty) = self.loop_break_ty(t).or_else(|| self.loop_break_ty(e)) {
                        return Some(ty);
                    }
                }
                Stmt::While(_, b)
                | Stmt::For { body: b, .. }
                | Stmt::ForEach { body: b, .. }
                | Stmt::Guard { else_body: b, .. }
                | Stmt::Repeat { body: b, .. }
                | Stmt::Bench { body: b, .. }
                | Stmt::Batch { body: b, .. } => {
                    if let Some(ty) = self.loop_break_ty(b) {
                        return Some(ty);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn expr_ty(&self, e: &Expr) -> Ty {
        match e {
            Expr::Located(inner, _) => self.expr_ty(inner),
            Expr::Ok(inner) => Ty::Result(Box::new(self.expr_ty(inner)), Box::new(Ty::Void)),
            Expr::Err(inner) => Ty::Result(Box::new(Ty::Void), Box::new(self.expr_ty(inner))),
            Expr::Ref(inner) => Ty::Ref(Box::new(self.expr_ty(inner))),
            Expr::MutRef(inner) => Ty::MutRef(Box::new(self.expr_ty(inner))),
            Expr::Deref(inner) => match self.expr_ty(inner) {
                Ty::Ref(t) | Ty::MutRef(t) => *t,
                other => other,
            },
            Expr::Cast(_, target) => target.clone(),
            Expr::Loop { body, .. } => self.loop_break_ty(body).unwrap_or(Ty::Void),
            Expr::Try(inner) => match self.expr_ty(inner) {
                Ty::Result(ok_t, _) => *ok_t,
                Ty::Option(inner_t) => *inner_t,
                other => other,
            },
            Expr::Spawn { body, expr } => {
                let mut inner_vars = self.var_ty.clone();
                let mut ret_ty = None;
                infer_spawn_body_ret_ty(
                    body,
                    &mut inner_vars,
                    &self.struct_fields,
                    &self.fn_ret,
                    &mut ret_ty,
                );
                let final_ret = if let Some(ex) = expr {
                    let saved = self.var_ty.clone();
                    // temporarily evaluate expr type using inner_vars via helper
                    let _ = saved;
                    infer_expr_ty_with(&inner_vars, &self.struct_fields, &self.fn_ret, ex)
                } else {
                    ret_ty.unwrap_or(Ty::Void)
                };
                Ty::Task(Box::new(final_ret))
            }
            Expr::Join(inner) => match self.expr_ty(inner) {
                Ty::Task(t) => *t,
                other => other,
            },
            Expr::Grad { .. } => Ty::F64,
            Expr::ParMap { var, iter, body } => {
                let elem_in = match self.expr_ty(iter) {
                    Ty::List(t) => *t,
                    _ => Ty::I64,
                };
                let mut inner_vars = self.var_ty.clone();
                inner_vars.insert(var.clone(), elem_in);
                let mut ret_ty = None;
                infer_spawn_body_ret_ty(
                    body,
                    &mut inner_vars,
                    &self.struct_fields,
                    &self.fn_ret,
                    &mut ret_ty,
                );
                Ty::List(Box::new(ret_ty.unwrap_or(Ty::I64)))
            }
            Expr::CaptureForeign { ret_ty, .. } => {
                let ok_ty = ret_ty.clone().unwrap_or(Ty::Str);
                Ty::Result(Box::new(ok_ty), Box::new(Ty::Str))
            }
            Expr::EnumInit { enum_name, .. } => Ty::Enum(enum_name.clone().unwrap_or_default()),
            Expr::GenericCall(n, _, _) => self.fn_ret.get(n).cloned().unwrap_or(Ty::I64),
            Expr::GenericStructInit(n, _, _) => Ty::Struct(n.clone()),
            Expr::Ternary(_, yes, no) => {
                let yt = self.expr_ty(yes);
                let nt = self.expr_ty(no);
                if matches!(yt, Ty::Option(ref inner) if **inner == Ty::Void)
                    && !matches!(nt, Ty::Option(ref inner) if **inner == Ty::Void)
                {
                    if matches!(nt, Ty::Option(_)) {
                        nt
                    } else {
                        Ty::Option(Box::new(nt))
                    }
                } else if matches!(nt, Ty::Option(ref inner) if **inner == Ty::Void)
                    && !matches!(yt, Ty::Option(ref inner) if **inner == Ty::Void)
                {
                    if matches!(yt, Ty::Option(_)) {
                        yt
                    } else {
                        Ty::Option(Box::new(yt))
                    }
                } else if matches!(nt, Ty::Option(ref inner) if **inner == yt) {
                    nt
                } else {
                    yt
                }
            }
            Expr::Match(scrutinee, arms) => {
                let scrut_ty = self.expr_ty(scrutinee);
                let mut result = Ty::I64;
                if let Some(arm) = arms.first() {
                    result = match (strip_located(&arm.value), &arm.pattern) {
                        (Expr::Var(id), MatchPattern::Bind(b)) if id == b => scrut_ty.clone(),
                        (Expr::Var(id), MatchPattern::Ok(b)) if id == b => {
                            if let Ty::Result(ok_t, _) = &scrut_ty {
                                (**ok_t).clone()
                            } else {
                                self.expr_ty(&arm.value)
                            }
                        }
                        (Expr::Var(id), MatchPattern::Err(b)) if id == b => {
                            if let Ty::Result(_, err_t) = &scrut_ty {
                                (**err_t).clone()
                            } else {
                                self.expr_ty(&arm.value)
                            }
                        }
                        (
                            Expr::Var(id),
                            MatchPattern::Variant {
                                variant, bindings, ..
                            },
                        ) => {
                            if let (Ty::Enum(ename), Some(idx)) =
                                (&scrut_ty, bindings.iter().position(|b| b == id))
                            {
                                self.enum_defs
                                    .get(ename)
                                    .and_then(|en| en.variants.iter().find(|v| v.name == *variant))
                                    .and_then(|v| v.fields.get(idx))
                                    .cloned()
                                    .unwrap_or_else(|| self.expr_ty(&arm.value))
                            } else {
                                self.expr_ty(&arm.value)
                            }
                        }
                        (Expr::Var(id), MatchPattern::Struct { name, fields }) => {
                            if let Some((fname, _)) = fields.iter().find(|(_, b)| b == id) {
                                self.struct_fields
                                    .get(name)
                                    .and_then(|sf| sf.get(fname))
                                    .cloned()
                                    .unwrap_or_else(|| self.expr_ty(&arm.value))
                            } else {
                                self.expr_ty(&arm.value)
                            }
                        }
                        _ => self.expr_ty(&arm.value),
                    };
                }
                result
            }

            Expr::Int(_) => Ty::I64,
            Expr::Float(_) => Ty::F64,
            Expr::Bool(_) => Ty::Bool,
            Expr::Null => Ty::Option(Box::new(Ty::Void)),
            Expr::Not(_) => Ty::Bool,
            Expr::Neg(inner) => self.expr_ty(inner),
            Expr::Str(_) => Ty::Str,
            Expr::Array(items) => {
                if items.is_empty() {
                    return Ty::List(Box::new(Ty::I64));
                }
                let mut elem_ty: Option<Ty> = None;
                let mut mixed = false;
                for item in items {
                    let t = match strip_located(item) {
                        Expr::Spread(inner) => match self.expr_ty(inner) {
                            Ty::List(t) => *t,
                            _ => Ty::I64,
                        },
                        _ => self.expr_ty(item),
                    };
                    if let Some(ref cur) = elem_ty {
                        if *cur != t {
                            mixed = true;
                        }
                    } else {
                        elem_ty = Some(t);
                    }
                }
                if mixed {
                    Ty::List(Box::new(Ty::Any))
                } else {
                    Ty::List(Box::new(elem_ty.unwrap_or(Ty::I64)))
                }
            }
            Expr::Spread(inner) => self.expr_ty(inner),
            Expr::Tuple(items) => Ty::Tuple(items.iter().map(|item| self.expr_ty(item)).collect()),
            Expr::Index(base, _) => match self.expr_ty(base) {
                Ty::List(inner) => *inner,
                _ => Ty::I64,
            },
            Expr::Slice(base, _, _, _) => match self.expr_ty(base) {
                Ty::List(inner) => Ty::List(inner),
                _ => Ty::Str,
            },
            Expr::Range { .. } => Ty::Range,
            Expr::Var(n) => self.var_ty.get(n).cloned().unwrap_or(Ty::I64),
            Expr::MethodCall(recv, method, _) => {
                let rt = self.expr_ty(recv);
                if let Ty::Result(ok_t, err_t) = rt {
                    return match method.as_str() {
                        "is_ok" | "is_err" => Ty::Bool,
                        "unwrap" | "unwrap_or" => *ok_t,
                        "unwrap_err" => *err_t,
                        _ => Ty::I64,
                    };
                }
                let elem_ty = match rt {
                    Ty::List(inner) => *inner,
                    _ => Ty::I64,
                };
                match method.as_str() {
                    "contains" => Ty::Bool,
                    "push" | "clear" | "sort" | "reverse" | "insert" => Ty::Void,
                    "pop" | "remove" => elem_ty,
                    "len" => Ty::I64,
                    _ => Ty::I64,
                }
            }
            Expr::Call(n, args) => {
                if matches!(
                    n.as_str(),
                    "tensor_scale"
                        | "tensor_add"
                        | "tensor_sub"
                        | "tensor_mul"
                        | "tensor_relu"
                        | "tensor_sigmoid"
                        | "tensor_zeros"
                        | "tensor_softmax"
                        | "tensor_norm"
                        | "tensor_clip"
                        | "tensor_randn"
                        | "matmul"
                ) {
                    return Ty::List(Box::new(Ty::F64));
                }
                if n == "tensor_argmax" {
                    return Ty::I64;
                }
                if matches!(
                    n.as_str(),
                    "tensor_sum"
                        | "tensor_mean"
                        | "tensor_dot"
                        | "tensor_cosine_sim"
                        | "mse_loss"
                        | "cross_entropy"
                        | "sqrt"
                        | "pow"
                        | "sin"
                        | "cos"
                        | "tan"
                        | "floor"
                        | "ceil"
                        | "fabs"
                        | "rand_float"
                ) {
                    return Ty::F64;
                }
                if matches!(
                    n.as_str(),
                    "fs_exists"
                        | "fs_remove"
                        | "fs_mkdir"
                        | "map_has"
                        | "map_remove"
                        | "set_insert"
                        | "set_contains"
                        | "set_remove"
                        | "regex_match"
                ) {
                    return Ty::Bool;
                }
                if matches!(
                    n.as_str(),
                    "json_stringify_kv"
                        | "format"
                        | "env_get"
                        | "url_encode"
                        | "str_trim"
                        | "path_basename"
                        | "uuid_v4"
                        | "base64_encode"
                        | "os_name"
                ) {
                    return Ty::Str;
                }
                if n == "hash_fnv1a" || n == "time_unix_ms" {
                    return Ty::I64;
                }
                if let Some(rt) = stdlib_builtin_ret_ty(n) {
                    return rt;
                }
                if n == "dbg" {
                    return args
                        .first()
                        .map(|a| self.expr_ty(&a.value))
                        .unwrap_or(Ty::I64);
                }
                if matches!(n.as_str(), "fs_read" | "json_get_str") {
                    return Ty::Result(Box::new(Ty::Str), Box::new(Ty::Str));
                }
                if matches!(n.as_str(), "fs_write" | "json_get_int" | "map_get") {
                    return Ty::Result(Box::new(Ty::I64), Box::new(Ty::Str));
                }
                if n == "json_get_bool" {
                    return Ty::Result(Box::new(Ty::Bool), Box::new(Ty::Str));
                }
                if n == "map_new" {
                    return Ty::HashMap;
                }
                if n == "set_new" {
                    return Ty::HashSet;
                }
                if n == "assert" || n == "panic" {
                    return Ty::Void;
                }
                self.fn_ret.get(n).cloned().unwrap_or(Ty::I64)
            }
            Expr::PythonCall { module, .. } => {
                if module == "cmath" {
                    Ty::Str
                } else {
                    Ty::F64
                }
            }
            Expr::StructInit(n, _) => Ty::Struct(n.clone()),
            Expr::Field(base, field) => {
                let mut bt = self.expr_ty(base);
                while let Ty::Ref(inner) | Ty::MutRef(inner) = bt {
                    bt = *inner;
                }
                match bt {
                    Ty::Struct(ref n) => self
                        .struct_fields
                        .get(n)
                        .and_then(|m| m.get(field))
                        .cloned()
                        .unwrap_or(Ty::I64),
                    _ => Ty::I64,
                }
            }
            Expr::OptField(base, field) => {
                let fty = match self.expr_ty(base) {
                    Ty::Option(inner) => match *inner {
                        Ty::Struct(ref n) => self
                            .struct_fields
                            .get(n)
                            .and_then(|m| m.get(field))
                            .cloned()
                            .unwrap_or(Ty::I64),
                        _ => Ty::I64,
                    },
                    _ => Ty::I64,
                };
                if matches!(fty, Ty::Option(_)) {
                    fty
                } else {
                    Ty::Option(Box::new(fty))
                }
            }
            Expr::NullCoalesce(lhs, rhs) => {
                let lt = self.expr_ty(lhs);
                let rt = self.expr_ty(rhs);
                match lt {
                    Ty::Option(inner) if *inner != Ty::Void => {
                        if rt == *inner {
                            *inner
                        } else {
                            Ty::Option(inner)
                        }
                    }
                    _ => rt,
                }
            }
            Expr::Bin(l, op, r) => match op {
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Gt
                | BinOp::Le
                | BinOp::Ge
                | BinOp::And
                | BinOp::Or => Ty::Bool,
                _ => {
                    let lt = self.expr_ty(l);
                    let rt = self.expr_ty(r);
                    if lt == Ty::F64 && rt == Ty::F64 {
                        Ty::F64
                    } else {
                        Ty::I64
                    }
                }
            },
        }
    }

    fn coerce_expr(&mut self, e: &Expr, expected: &Ty) -> String {
        if *expected == Ty::Any {
            let actual = self.expr_ty(e);
            if actual != Ty::Any {
                let val = self.expr(e);
                return match actual {
                    Ty::I64 => format!("velox_any_from_i64({})", val),
                    Ty::F64 => format!("velox_any_from_f64({})", val),
                    Ty::Bool => format!("velox_any_from_bool({})", val),
                    Ty::Str => format!("velox_any_from_str({})", val),
                    _ => val,
                };
            }
        }
        if let Ty::List(exp_inner) = expected {
            if let Expr::Array(items) = strip_located(e) {
                if items.is_empty() {
                    return format!("velox_list_{}_new()", list_suffix(exp_inner));
                }
                if **exp_inner == Ty::Any && self.expr_ty(e) != Ty::List(Box::new(Ty::Any)) {
                    let values: Vec<String> = items
                        .iter()
                        .map(|item| self.coerce_expr(item, &Ty::Any))
                        .collect();
                    return format!(
                        "velox_list_any_from_array({}, (velox_any[]){{{}}})",
                        values.len(),
                        values.join(", ")
                    );
                }
            }
        }
        if let Ty::Result(ok_t, err_t) = expected {
            match strip_located(e) {
                Expr::Ok(inner) => {
                    let ic = self.coerce_expr(inner, ok_t);
                    return format!(
                        "(({}){{ .is_ok = true, .data.ok_val = {} }})",
                        result_c_name(ok_t, err_t),
                        ic
                    );
                }
                Expr::Err(inner) => {
                    let ic = self.coerce_expr(inner, err_t);
                    return format!(
                        "(({}){{ .is_ok = false, .data.err_val = {} }})",
                        result_c_name(ok_t, err_t),
                        ic
                    );
                }
                _ => {}
            }
        }
        if let Ty::Union(variants) = expected {
            let actual = self.expr_ty(e);
            if &actual != expected {
                if let Some((idx, vty)) = variants.iter().enumerate().find(|(_, v)| **v == actual) {
                    let vc = self.coerce_expr(e, vty);
                    return format!(
                        "(({}){{ .tag = {}, .data.v{} = {} }})",
                        union_c_name(variants),
                        idx,
                        idx,
                        vc
                    );
                }
            }
        }
        if let Ty::Option(exp_inner) = expected {
            if **exp_inner != Ty::Void {
                if matches!(strip_located(e), Expr::Null) {
                    return format!("(({}){{ .has_value = false }})", option_c_name(exp_inner));
                }
                let actual = self.expr_ty(e);
                if &actual != expected {
                    let inner_c = self.coerce_expr(e, exp_inner);
                    return format!(
                        "(({}){{ .has_value = true, .value = {} }})",
                        option_c_name(exp_inner),
                        inner_c
                    );
                }
            }
        }
        self.expr(e)
    }

    fn expr(&mut self, e: &Expr) -> String {
        match e {
            Expr::Located(inner, _) => self.expr(inner),
            Expr::Ok(inner) => {
                let it = self.expr_ty(inner);
                let ic = self.expr(inner);
                format!(
                    "(({}){{ .is_ok = true, .data.ok_val = {} }})",
                    result_c_name(&it, &Ty::Void),
                    ic
                )
            }
            Expr::Err(inner) => {
                let it = self.expr_ty(inner);
                let ic = self.expr(inner);
                format!(
                    "(({}){{ .is_ok = false, .data.err_val = {} }})",
                    result_c_name(&Ty::Void, &it),
                    ic
                )
            }
            Expr::Ref(inner) | Expr::MutRef(inner) => format!("(&({}))", self.expr(inner)),
            Expr::Deref(inner) => format!("(*({}))", self.expr(inner)),
            Expr::Cast(inner, target) => {
                format!("(({})({}))", c_ty(target), self.expr(inner))
            }
            Expr::Spawn { body, expr } => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let task_ty = self.expr_ty(e);
                let ret_ty = match task_ty {
                    Ty::Task(inner) => *inner,
                    _ => Ty::Void,
                };
                let handle_c = task_c_name(&ret_ty);

                let mut free_vars = HashSet::new();
                let mut bound = HashSet::new();
                collect_free_vars_stmts(body, &mut bound, &mut free_vars);
                if let Some(ex) = expr {
                    collect_free_vars_expr(ex, &bound, &mut free_vars);
                }
                let mut captures: Vec<(String, Ty)> = free_vars
                    .into_iter()
                    .filter(|v| !self.static_ty.contains_key(v))
                    .filter_map(|v| self.var_ty.get(&v).cloned().map(|t| (v, t)))
                    .collect();
                captures.sort_by(|a, b| a.0.cmp(&b.0));

                let saved_out = std::mem::take(&mut self.out);
                let saved_vars = self.var_ty.clone();
                let saved_defers = std::mem::take(&mut self.defer_stack);
                let saved_traces = std::mem::take(&mut self.trace_stack);
                let saved_loops = std::mem::take(&mut self.loop_labels);
                let saved_tx = std::mem::take(&mut self.tx_stack);
                let saved_spawn = self.in_spawn_ret.replace(ret_ty.clone());

                for st in body {
                    self.emit_stmt(st, 1);
                }
                if let Some(ex) = expr {
                    let ex_c = self.coerce_expr(ex, &ret_ty);
                    if ret_ty != Ty::Void {
                        self.out
                            .push_str(&format!("  _t->base.result = {};\n", ex_c));
                    } else {
                        self.out.push_str(&format!("  (void)({});\n", ex_c));
                    }
                }
                self.emit_defers(1);
                self.emit_trace_ends(1);
                let worker_body = std::mem::replace(&mut self.out, saved_out);
                self.var_ty = saved_vars;
                self.defer_stack = saved_defers;
                self.trace_stack = saved_traces;
                self.loop_labels = saved_loops;
                self.tx_stack = saved_tx;
                self.in_spawn_ret = saved_spawn;

                let mut def = format!(
                    "typedef struct {{\n  {handle_c} base;\n",
                    handle_c = handle_c
                );
                for (vn, vt) in &captures {
                    def.push_str(&format!("  {} {};\n", c_ty(vt), c_var_name(vn)));
                }
                def.push_str(&format!("}} velox_task_site_{id};\n", id = id));
                def.push_str(&format!(
                    "static void *velox_task_fn_{id}(void *_arg) {{\n  velox_task_site_{id} *_t = (velox_task_site_{id}*)_arg;\n  (void)_t;\n",
                    id = id
                ));
                for (vn, vt) in &captures {
                    let cv = c_var_name(vn);
                    def.push_str(&format!("  {} {cv} = _t->{cv};\n", c_ty(vt), cv = cv));
                }
                def.push_str(&worker_body);
                def.push_str("  return NULL;\n}\n");
                self.hoisted_defs.push_str(&def);

                let mut call = format!(
                    "({{ velox_task_site_{id} *_h = (velox_task_site_{id}*)calloc(1, sizeof(velox_task_site_{id})); ",
                    id = id
                );
                for (vn, _) in &captures {
                    let cv = c_var_name(vn);
                    call.push_str(&format!("_h->{cv} = {cv}; ", cv = cv));
                }
                call.push_str(&format!(
                    "pthread_create(&_h->base.tid, NULL, velox_task_fn_{id}, _h); &_h->base; }})",
                    id = id
                ));
                call
            }
            Expr::Join(inner) => {
                let inner_ty = self.expr_ty(inner);
                let ret_ty = match inner_ty {
                    Ty::Task(t) => *t,
                    other => other,
                };
                let handle_c = task_c_name(&ret_ty);
                let inner_c = self.expr(inner);
                if ret_ty == Ty::Void {
                    format!(
                        "({{ {handle_c} *_jh = {inner_c}; if (!_jh || atomic_exchange(&_jh->joined, 1) != 0) velox_panic(\"Task already joined\"); pthread_join(_jh->tid, NULL); free(_jh); (void)0; }})",
                        handle_c = handle_c,
                        inner_c = inner_c
                    )
                } else {
                    let ret_c = c_ty(&ret_ty);
                    format!(
                        "({{ {handle_c} *_jh = {inner_c}; if (!_jh || atomic_exchange(&_jh->joined, 1) != 0) velox_panic(\"Task already joined\"); pthread_join(_jh->tid, NULL); {ret_c} _jr = _jh->result; free(_jh); _jr; }})",
                        handle_c = handle_c,
                        inner_c = inner_c,
                        ret_c = ret_c
                    )
                }
            }
            Expr::Grad { var, at, body } => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let at_c = self.expr(at);

                if let [single] = body.as_slice() {
                    let ret_expr = match single {
                        Stmt::Return(Some(ex)) | Stmt::Expr(ex) => Some(ex),
                        _ => None,
                    };
                    if let Some(ex) = ret_expr {
                        let seed_var = format!("_vdx_{id}");
                        if let Some(dual_c) = try_emit_dual(ex, var, &seed_var, &self.var_ty) {
                            return format!(
                                "({{ velox_dual {seed_var} = {{ (double)({at_c}), 1.0 }}; ({dual_c}).d; }})"
                            );
                        }
                    }
                }

                let mut free_vars = HashSet::new();
                let mut bound = HashSet::new();
                bound.insert(var.clone());
                collect_free_vars_stmts(body, &mut bound, &mut free_vars);
                let mut captures: Vec<(String, Ty)> = free_vars
                    .into_iter()
                    .filter(|v| !self.static_ty.contains_key(v))
                    .filter_map(|v| self.var_ty.get(&v).cloned().map(|t| (v, t)))
                    .collect();
                captures.sort_by(|a, b| a.0.cmp(&b.0));

                let saved_out = std::mem::take(&mut self.out);
                let saved_vars = self.var_ty.clone();
                let saved_defers = std::mem::take(&mut self.defer_stack);
                let saved_traces = std::mem::take(&mut self.trace_stack);
                let saved_loops = std::mem::take(&mut self.loop_labels);
                let saved_tx = std::mem::take(&mut self.tx_stack);
                let saved_spawn = self.in_spawn_ret.take();
                let saved_ensures = std::mem::take(&mut self.current_ensures);
                let saved_fn =
                    std::mem::replace(&mut self.current_fn, format!("__velox_grad_{}", id));
                self.fn_ret.insert(self.current_fn.clone(), Ty::F64);
                self.var_ty.insert(var.clone(), Ty::F64);
                for st in body {
                    self.emit_stmt(st, 1);
                }
                let fn_body = std::mem::replace(&mut self.out, saved_out);
                self.var_ty = saved_vars;
                self.defer_stack = saved_defers;
                self.trace_stack = saved_traces;
                self.loop_labels = saved_loops;
                self.tx_stack = saved_tx;
                self.in_spawn_ret = saved_spawn;
                self.current_ensures = saved_ensures;
                self.current_fn = saved_fn;

                let mut params = vec![format!("double {}", c_var_name(var))];
                let mut call_tail = Vec::new();
                for (vn, vt) in &captures {
                    let cv = c_var_name(vn);
                    params.push(format!("{} {}", c_ty(vt), cv));
                    call_tail.push(cv);
                }
                let def = format!(
                    "static double velox_grad_fn_{id}({params}) {{\n{body}}}\n",
                    id = id,
                    params = params.join(", "),
                    body = fn_body
                );
                self.hoisted_defs.push_str(&def);
                let tail = if call_tail.is_empty() {
                    String::new()
                } else {
                    format!(", {}", call_tail.join(", "))
                };
                format!(
                    "({{ double _gx = ({at}); double _gh = 1e-4; (velox_grad_fn_{id}(_gx - 2.0 * _gh{tail}) - 8.0 * velox_grad_fn_{id}(_gx - _gh{tail}) + 8.0 * velox_grad_fn_{id}(_gx + _gh{tail}) - velox_grad_fn_{id}(_gx + 2.0 * _gh{tail})) / (12.0 * _gh); }})",
                    at = at_c,
                    id = id,
                    tail = tail
                )
            }
            Expr::ParMap { var, iter, body } => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let in_list_ty = self.expr_ty(iter);
                let in_elem_ty = match in_list_ty {
                    Ty::List(t) => *t,
                    _ => Ty::I64,
                };
                let out_elem_ty = match self.expr_ty(e) {
                    Ty::List(t) => *t,
                    _ => Ty::I64,
                };
                let in_sfx = list_suffix(&in_elem_ty);
                let out_sfx = list_suffix(&out_elem_ty);
                let iter_c = self.expr(iter);

                let mut free_vars = HashSet::new();
                let mut bound = HashSet::new();
                bound.insert(var.clone());
                collect_free_vars_stmts(body, &mut bound, &mut free_vars);
                let mut captures: Vec<(String, Ty)> = free_vars
                    .into_iter()
                    .filter(|v| !self.static_ty.contains_key(v))
                    .filter_map(|v| self.var_ty.get(&v).cloned().map(|t| (v, t)))
                    .collect();
                captures.sort_by(|a, b| a.0.cmp(&b.0));

                let saved_out = std::mem::take(&mut self.out);
                let saved_vars = self.var_ty.clone();
                let saved_defers = std::mem::take(&mut self.defer_stack);
                let saved_traces = std::mem::take(&mut self.trace_stack);
                let saved_loops = std::mem::take(&mut self.loop_labels);
                let saved_tx = std::mem::take(&mut self.tx_stack);
                let saved_spawn = self.in_spawn_ret.take();
                let saved_ensures = std::mem::take(&mut self.current_ensures);
                let saved_fn =
                    std::mem::replace(&mut self.current_fn, format!("__velox_pmap_{}", id));
                self.fn_ret
                    .insert(self.current_fn.clone(), out_elem_ty.clone());
                self.var_ty.insert(var.clone(), in_elem_ty.clone());
                for st in body {
                    self.emit_stmt(st, 1);
                }
                let fn_body = std::mem::replace(&mut self.out, saved_out);
                self.var_ty = saved_vars;
                self.defer_stack = saved_defers;
                self.trace_stack = saved_traces;
                self.loop_labels = saved_loops;
                self.tx_stack = saved_tx;
                self.in_spawn_ret = saved_spawn;
                self.current_ensures = saved_ensures;
                self.current_fn = saved_fn;

                let mut params = vec![format!("{} {}", c_ty(&in_elem_ty), c_var_name(var))];
                let mut call_tail = Vec::new();
                for (vn, vt) in &captures {
                    let cv = c_var_name(vn);
                    params.push(format!("{} {}", c_ty(vt), cv));
                    call_tail.push(cv);
                }
                let def = format!(
                    "static {ret} velox_pmap_fn_{id}({params}) {{\n{body}}}\n",
                    ret = c_ty(&out_elem_ty),
                    id = id,
                    params = params.join(", "),
                    body = fn_body
                );
                self.hoisted_defs.push_str(&def);
                let tail = if call_tail.is_empty() {
                    String::new()
                } else {
                    format!(", {}", call_tail.join(", "))
                };
                let can_omp = matches!(out_elem_ty, Ty::I64 | Ty::F64 | Ty::Bool)
                    && !stmt_calls_non_omp_safe(body);
                let omp_pragma = if can_omp {
                    "_Pragma(\"omp parallel for\") "
                } else {
                    ""
                };
                format!(
                    "({{ int64_t _psrc = {iter_c}; int64_t _plen = velox_list_{in_sfx}_len(_psrc); {out_ct} *_pbuf = ({out_ct}*)calloc((size_t)(_plen > 0 ? _plen : 1), sizeof({out_ct})); if (!_pbuf) velox_runtime_fail(\"out of memory in par_map\"); {omp_pragma}for (int64_t _pi = 0; _pi < _plen; _pi++) {{ _pbuf[_pi] = velox_pmap_fn_{id}(velox_list_{in_sfx}_get(_psrc, _pi){tail}); }} int64_t _pout = velox_list_{out_sfx}_from_array((size_t)_plen, _pbuf); free(_pbuf); _pout; }})",
                    iter_c = iter_c,
                    in_sfx = in_sfx,
                    out_sfx = out_sfx,
                    out_ct = c_ty(&out_elem_ty),
                    omp_pragma = omp_pragma,
                    id = id,
                    tail = tail
                )
            }
            Expr::CaptureForeign {
                lang,
                env_args,
                ret_ty,
                timeout_ms,
                code,
            } => {
                let ok_ty = ret_ty.clone().unwrap_or(Ty::Str);
                let rty = result_c_name(&ok_ty, &Ty::Str);
                let json_setup = self.emit_foreign_input_json(env_args, "_fjin");
                let wrapped = wrap_foreign_code(lang, env_args, code);
                let code_c = self.c_str_literal(&wrapped);
                let lang_c = self.c_str_literal(lang);
                let t_expr = timeout_ms
                    .as_ref()
                    .map(|e| self.expr(e))
                    .unwrap_or_else(|| "0".to_string());
                let inherit = if self.foreign_inherit_env {
                    "true"
                } else {
                    "false"
                };
                if let Some(rt) = ret_ty {
                    let decode_block = self.emit_json_decode_into(rt, "_fjp", "_r.data.ok_val");
                    format!(
                        "({{ {rty} _r; {json_setup} char *_fout = NULL, *_fret = NULL, *_ferr = NULL; bool _fok = velox_foreign_run({lang_c}, {code_c}, _fjin.data, true, {inherit}, (int64_t)({t_expr}), &_fout, &_fret, &_ferr); free(_fjin.data); if (!_fok) {{ _r.is_ok = false; _r.data.err_val = _ferr ? _ferr : \"foreign block failed\"; }} else {{ const char *_src = (_fret && _fret[0]) ? _fret : _fout; const char *_fjp = _src ? _src : \"\"; bool _dec_ok = true; {decode_block} if (_dec_ok) {{ velox_j_ws(&_fjp); if (*_fjp != '\\0') _dec_ok = false; }} if (_dec_ok) {{ _r.is_ok = true; }} else {{ _r.is_ok = false; _r.data.err_val = \"failed to decode foreign return value\"; }} free(_fout); free(_fret); }} _r; }})",
                        rty = rty,
                        json_setup = json_setup,
                        lang_c = lang_c,
                        code_c = code_c,
                        inherit = inherit,
                        t_expr = t_expr,
                        decode_block = decode_block,
                    )
                } else {
                    format!(
                        "({{ {rty} _r; {json_setup} char *_fout = NULL, *_fret = NULL, *_ferr = NULL; bool _fok = velox_foreign_run({lang_c}, {code_c}, _fjin.data, true, {inherit}, (int64_t)({t_expr}), &_fout, &_fret, &_ferr); free(_fjin.data); if (!_fok) {{ _r.is_ok = false; _r.data.err_val = _ferr ? _ferr : \"foreign block failed\"; }} else {{ _r.is_ok = true; _r.data.ok_val = _fout ? _fout : \"\"; free(_fret); }} _r; }})",
                        rty = rty,
                        json_setup = json_setup,
                        lang_c = lang_c,
                        code_c = code_c,
                        inherit = inherit,
                        t_expr = t_expr,
                    )
                }
            }
            Expr::Try(inner) => {
                let it = self.expr_ty(inner);
                let ic = self.expr(inner);
                let tmp = self.fresh_temp();
                let fn_ret = self
                    .fn_ret
                    .get(&self.current_fn)
                    .cloned()
                    .unwrap_or(Ty::Void);
                let mut cleanup_code = String::new();
                if !self.defer_stack.is_empty() || !self.trace_stack.is_empty() {
                    let saved_out = std::mem::take(&mut self.out);
                    self.emit_defers(0);
                    self.emit_trace_ends(0);
                    cleanup_code = std::mem::replace(&mut self.out, saved_out);
                }
                match it {
                    Ty::Result(_, _) => format!(
                        "({{ {} {} = {}; if (!{}.is_ok) {{ {} return ({}){{ .is_ok = false, .data.err_val = {}.data.err_val }}; }} {}.data.ok_val; }})",
                        c_ty(&it),
                        tmp,
                        ic,
                        tmp,
                        cleanup_code,
                        c_ty(&fn_ret),
                        tmp,
                        tmp
                    ),
                    Ty::Option(_) => format!(
                        "({{ {} {} = {}; if (!{}.has_value) {{ {} return ({}){{ .has_value = false }}; }} {}.value; }})",
                        c_ty(&it),
                        tmp,
                        ic,
                        tmp,
                        cleanup_code,
                        c_ty(&fn_ret),
                        tmp
                    ),
                    _ => ic,
                }
            }
            Expr::Loop { label, body } => {
                let res_ty = self.expr_ty(e);
                let id = self.temp_counter;
                self.temp_counter += 1;
                let cont_lbl = format!("_vlcont_{}", id);
                let brk_lbl = format!("_vlbrk_{}", id);
                let res_var = if res_ty != Ty::Void {
                    Some(format!("_vlres_{}", id))
                } else {
                    None
                };
                self.loop_labels.push(CLoopFrame {
                    velox_label: label.clone(),
                    cont_c_label: cont_lbl.clone(),
                    brk_c_label: brk_lbl.clone(),
                    res_var: res_var.clone(),
                });
                let saved_out = std::mem::take(&mut self.out);
                let saved_vars = self.var_ty.clone();
                if self.in_timeout {
                    self.out.push_str("pthread_testcancel(); ");
                }
                for s in body {
                    self.emit_stmt(s, 0);
                }
                let body_c = std::mem::replace(&mut self.out, saved_out);
                self.var_ty = saved_vars;
                self.loop_labels.pop();
                if let Some(rv) = res_var {
                    format!(
                        "({{ {} {}; while (1) {{ {} {}:; }} {}:; {}; }})",
                        c_ty(&res_ty),
                        rv,
                        body_c,
                        cont_lbl,
                        brk_lbl,
                        rv
                    )
                } else {
                    format!(
                        "({{ while (1) {{ {} {}:; }} {}:; (void)0; }})",
                        body_c, cont_lbl, brk_lbl
                    )
                }
            }
            Expr::EnumInit {
                enum_name,
                variant,
                args,
            } => {
                let ename = enum_name.as_deref().unwrap_or("");
                let en = self.enum_defs.get(ename).cloned();
                let cname = c_enum_name(ename);
                if let Some(en) = en {
                    if let Some((vi, vdef)) = en
                        .variants
                        .iter()
                        .enumerate()
                        .find(|(_, v)| v.name == *variant)
                    {
                        if vdef.fields.is_empty() {
                            return format!("(({}){{ .tag = {} }})", cname, vi);
                        } else {
                            let vals: Vec<String> = args
                                .iter()
                                .zip(vdef.fields.iter())
                                .map(|(a, ft)| self.coerce_expr(a, ft))
                                .collect();
                            return format!(
                                "(({}){{ .tag = {}, .data.v{} = {{ {} }} }})",
                                cname,
                                vi,
                                vi,
                                vals.join(", ")
                            );
                        }
                    }
                }
                format!("(({}){{ .tag = 0 }})", cname)
            }
            Expr::GenericCall(_, _, _) | Expr::GenericStructInit(_, _, _) => "0".into(),
            Expr::Ternary(cond, yes, no) => {
                let res_ty = self.expr_ty(e);
                let c = self.expr(cond);
                let y = self.coerce_expr(yes, &res_ty);
                let n = self.coerce_expr(no, &res_ty);
                format!("({} ? {} : {})", c, y, n)
            }
            Expr::Match(scrutinee, arms) => {
                let scrut_ty = self.expr_ty(scrutinee);
                let selector = self.expr(scrutinee);
                let mvar = format!("velox_match_value_{}", self.temp_counter);
                self.temp_counter += 1;
                let res_ty = self.expr_ty(e);
                let mut fallback = "0".to_string();

                for arm in arms.iter().rev() {
                    let saved = self.var_ty.clone();
                    match &arm.pattern {
                        MatchPattern::Bind(name) => {
                            self.var_ty.insert(name.clone(), scrut_ty.clone());
                        }
                        MatchPattern::Ok(bind) => {
                            if let Ty::Result(ok_t, _) = &scrut_ty {
                                self.var_ty.insert(bind.clone(), (**ok_t).clone());
                            }
                        }
                        MatchPattern::Err(bind) => {
                            if let Ty::Result(_, err_t) = &scrut_ty {
                                self.var_ty.insert(bind.clone(), (**err_t).clone());
                            }
                        }
                        MatchPattern::Variant {
                            variant, bindings, ..
                        } => {
                            if let Ty::Enum(ename) = &scrut_ty {
                                if let Some(vdef) = self
                                    .enum_defs
                                    .get(ename)
                                    .and_then(|en| en.variants.iter().find(|v| v.name == *variant))
                                {
                                    for (b, ft) in bindings.iter().zip(vdef.fields.iter()) {
                                        self.var_ty.insert(b.clone(), ft.clone());
                                    }
                                }
                            }
                        }
                        MatchPattern::Struct { name, fields } => {
                            if let Some(sf) = self.struct_fields.get(name) {
                                for (fname, bname) in fields {
                                    if let Some(ft) = sf.get(fname) {
                                        self.var_ty.insert(bname.clone(), ft.clone());
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    let branch = if res_ty == Ty::Void {
                        self.expr(&arm.value)
                    } else {
                        self.coerce_expr(&arm.value, &res_ty)
                    };
                    let guard_expr = arm.guard.as_ref().map(|g| self.expr(g));
                    self.var_ty = saved;

                    fallback = match &arm.pattern {
                        MatchPattern::Int(n) => {
                            let cond = match guard_expr {
                                Some(g) => format!("(({} == {}) && ({}))", mvar, n, g),
                                None => format!("({} == {})", mvar, n),
                            };
                            format!("({} ? {} : {})", cond, branch, fallback)
                        }
                        MatchPattern::Bool(b) => {
                            let bv = if *b { "true" } else { "false" };
                            let cond = match guard_expr {
                                Some(g) => format!("(({} == {}) && ({}))", mvar, bv, g),
                                None => format!("({} == {})", mvar, bv),
                            };
                            format!("({} ? {} : {})", cond, branch, fallback)
                        }
                        MatchPattern::Str(s) => {
                            let eq = format!("(strcmp({}, \"{}\") == 0)", mvar, escape_c_string(s));
                            let cond = match guard_expr {
                                Some(g) => format!("({} && ({}))", eq, g),
                                None => eq,
                            };
                            format!("({} ? {} : {})", cond, branch, fallback)
                        }
                        MatchPattern::Ok(bind) => {
                            let bvar = c_var_name(bind);
                            let ok_ty = match &scrut_ty {
                                Ty::Result(ok_t, _) => (**ok_t).clone(),
                                _ => Ty::I64,
                            };
                            let bind_stmt = if ok_ty == Ty::Void {
                                String::new()
                            } else {
                                format!("{} {} = {}.data.ok_val; ", c_ty(&ok_ty), bvar, mvar)
                            };
                            match guard_expr {
                                Some(g) => {
                                    let ok_flag = self.fresh_temp();
                                    if res_ty == Ty::Void {
                                        format!(
                                            "({{ int {ok_flag} = 0; if ({mvar}.is_ok) {{ {bind_stmt}if ({g}) {{ {branch}; {ok_flag} = 1; }} }} if (!{ok_flag}) {{ {fallback}; }} (void)0; }})"
                                        )
                                    } else {
                                        let res_c = c_ty(&res_ty);
                                        let mtmp = self.fresh_temp();
                                        format!(
                                            "({{ int {ok_flag} = 0; {res_c} {mtmp}; if ({mvar}.is_ok) {{ {bind_stmt}if ({g}) {{ {mtmp} = {branch}; {ok_flag} = 1; }} }} if (!{ok_flag}) {{ {mtmp} = {fallback}; }} {mtmp}; }})"
                                        )
                                    }
                                }
                                None => format!(
                                    "({}.is_ok ? ({{ {}{}; }}) : {})",
                                    mvar, bind_stmt, branch, fallback
                                ),
                            }
                        }
                        MatchPattern::Err(bind) => {
                            let bvar = c_var_name(bind);
                            let err_ty = match &scrut_ty {
                                Ty::Result(_, err_t) => (**err_t).clone(),
                                _ => Ty::Str,
                            };
                            let bind_stmt = if err_ty == Ty::Void {
                                String::new()
                            } else {
                                format!("{} {} = {}.data.err_val; ", c_ty(&err_ty), bvar, mvar)
                            };
                            match guard_expr {
                                Some(g) => {
                                    let ok_flag = self.fresh_temp();
                                    if res_ty == Ty::Void {
                                        format!(
                                            "({{ int {ok_flag} = 0; if (!{mvar}.is_ok) {{ {bind_stmt}if ({g}) {{ {branch}; {ok_flag} = 1; }} }} if (!{ok_flag}) {{ {fallback}; }} (void)0; }})"
                                        )
                                    } else {
                                        let res_c = c_ty(&res_ty);
                                        let mtmp = self.fresh_temp();
                                        format!(
                                            "({{ int {ok_flag} = 0; {res_c} {mtmp}; if (!{mvar}.is_ok) {{ {bind_stmt}if ({g}) {{ {mtmp} = {branch}; {ok_flag} = 1; }} }} if (!{ok_flag}) {{ {mtmp} = {fallback}; }} {mtmp}; }})"
                                        )
                                    }
                                }
                                None => format!(
                                    "(!{}.is_ok ? ({{ {}{}; }}) : {})",
                                    mvar, bind_stmt, branch, fallback
                                ),
                            }
                        }
                        MatchPattern::Variant {
                            variant, bindings, ..
                        } => {
                            let (vi, field_tys) = if let Ty::Enum(ename) = &scrut_ty {
                                if let Some(en) = self.enum_defs.get(ename) {
                                    en.variants
                                        .iter()
                                        .enumerate()
                                        .find(|(_, v)| v.name == *variant)
                                        .map(|(i, v)| (i, v.fields.clone()))
                                        .unwrap_or((0, Vec::new()))
                                } else {
                                    (0, Vec::new())
                                }
                            } else {
                                (0, Vec::new())
                            };
                            let mut binds_c = String::new();
                            for (fi, (b, ft)) in bindings.iter().zip(field_tys.iter()).enumerate() {
                                binds_c.push_str(&format!(
                                    "{} {} = {}.data.v{}.f{}; ",
                                    c_ty(ft),
                                    c_var_name(b),
                                    mvar,
                                    vi,
                                    fi
                                ));
                            }
                            match guard_expr {
                                Some(g) => {
                                    let ok_flag = self.fresh_temp();
                                    if res_ty == Ty::Void {
                                        format!(
                                            "({{ int {ok_flag} = 0; if ({mvar}.tag == {vi}) {{ {binds_c}if ({g}) {{ {branch}; {ok_flag} = 1; }} }} if (!{ok_flag}) {{ {fallback}; }} (void)0; }})"
                                        )
                                    } else {
                                        let res_c = c_ty(&res_ty);
                                        let mtmp = self.fresh_temp();
                                        format!(
                                            "({{ int {ok_flag} = 0; {res_c} {mtmp}; if ({mvar}.tag == {vi}) {{ {binds_c}if ({g}) {{ {mtmp} = {branch}; {ok_flag} = 1; }} }} if (!{ok_flag}) {{ {mtmp} = {fallback}; }} {mtmp}; }})"
                                        )
                                    }
                                }
                                None => format!(
                                    "({}.tag == {} ? ({{ {} {}; }}) : {})",
                                    mvar, vi, binds_c, branch, fallback
                                ),
                            }
                        }
                        MatchPattern::Struct { name, fields } => {
                            let mut binds_c = String::new();
                            if let Some(sf) = self.struct_fields.get(name) {
                                for (fname, bname) in fields {
                                    if let Some(ft) = sf.get(fname) {
                                        binds_c.push_str(&format!(
                                            "{} {} = {}.{}; ",
                                            c_ty(ft),
                                            c_var_name(bname),
                                            mvar,
                                            c_field_name(fname)
                                        ));
                                    }
                                }
                            }
                            match guard_expr {
                                Some(g) => format!(
                                    "({{ {} ({} ? {} : {}); }})",
                                    binds_c, g, branch, fallback
                                ),
                                None => format!("({{ {} {}; }})", binds_c, branch),
                            }
                        }
                        MatchPattern::Bind(name) => {
                            let bvar = c_var_name(name);
                            let sc_c = c_ty(&scrut_ty);
                            match guard_expr {
                                Some(g) => format!(
                                    "({{ {} {} = {}; ({} ? {} : {}); }})",
                                    sc_c, bvar, mvar, g, branch, fallback
                                ),
                                None => {
                                    format!("({{ {} {} = {}; {}; }})", sc_c, bvar, mvar, branch)
                                }
                            }
                        }
                        MatchPattern::Wildcard => match guard_expr {
                            Some(g) => format!("(({}) ? {} : {})", g, branch, fallback),
                            None => branch,
                        },
                    };
                }

                format!(
                    "({{ {} {} = ({}); {}; }})",
                    c_ty(&scrut_ty),
                    mvar,
                    selector,
                    fallback
                )
            }

            Expr::Not(inner) => format!("(!{})", self.expr(inner)),
            Expr::Neg(inner) => {
                let value = self.expr(inner);
                if self.expr_ty(inner) == Ty::I64 {
                    format!("velox_i64_neg((int64_t)({}))", value)
                } else {
                    format!("(-{})", value)
                }
            }
            Expr::Int(n) => {
                if *n == i64::MIN {
                    "INT64_MIN".into()
                } else {
                    n.to_string()
                }
            }
            Expr::Bool(v) => {
                if *v {
                    "true".into()
                } else {
                    "false".into()
                }
            }
            Expr::Null => "((velox_opt_i64){ .has_value = false })".into(),
            Expr::Float(f) => {
                let s = format!("{}", f);
                if s.contains('.') || s.contains('e') || s.contains('E') {
                    s
                } else {
                    format!("{}.0", s)
                }
            }
            Expr::Str(s) => self.c_str_literal(s),
            Expr::Array(items) => {
                let list_ty = self.expr_ty(e);
                let elem_ty = match list_ty {
                    Ty::List(inner) => *inner,
                    _ => Ty::I64,
                };
                let sfx = list_suffix(&elem_ty);
                let has_spread = items
                    .iter()
                    .any(|item| matches!(strip_located(item), Expr::Spread(_)));
                if has_spread {
                    let tmp = self.fresh_temp();
                    let mut out = format!("({{ int64_t {} = velox_list_{}_new(); ", tmp, sfx);
                    for item in items {
                        if let Expr::Spread(inner) = strip_located(item) {
                            let sp = self.fresh_temp();
                            let len_v = self.fresh_temp();
                            let idx_v = self.fresh_temp();
                            let inner_c = self.expr(inner);
                            out.push_str(&format!(
                                "{{ int64_t {sp} = {inner}; int64_t {len} = velox_list_{sfx}_len({sp}); for (int64_t {i} = 0; {i} < {len}; {i}++) velox_list_{sfx}_push({arr}, velox_list_{sfx}_get({sp}, {i})); }} ",
                                sp = sp,
                                inner = inner_c,
                                len = len_v,
                                i = idx_v,
                                arr = tmp,
                                sfx = sfx
                            ));
                        } else {
                            out.push_str(&format!(
                                "velox_list_{}_push({}, {}); ",
                                sfx,
                                tmp,
                                self.coerce_expr(item, &elem_ty)
                            ));
                        }
                    }
                    out.push_str(&format!("{}; }})", tmp));
                    out
                } else {
                    let values: Vec<String> = items
                        .iter()
                        .map(|item| self.coerce_expr(item, &elem_ty))
                        .collect();
                    if values.is_empty() {
                        format!("velox_list_{}_new()", sfx)
                    } else {
                        format!(
                            "velox_list_{}_from_array({}, ({}[]){{{}}})",
                            sfx,
                            values.len(),
                            c_ty(&elem_ty),
                            values.join(", ")
                        )
                    }
                }
            }
            Expr::Spread(inner) => self.expr(inner),
            Expr::Tuple(items) => {
                let tys: Vec<Ty> = items.iter().map(|item| self.expr_ty(item)).collect();
                let tname = tuple_c_name(&tys);
                let fields: Vec<String> = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| format!(".f{} = {}", i, self.expr(item)))
                    .collect();
                format!("({}){{ {} }}", tname, fields.join(", "))
            }
            Expr::Index(base, index) => {
                let mut base_ty = self.expr_ty(base);
                let mut deref = false;
                while let Ty::Ref(inner) | Ty::MutRef(inner) = base_ty {
                    base_ty = *inner;
                    deref = true;
                }
                let base_c = if deref {
                    format!("(*({}))", self.expr(base))
                } else {
                    self.expr(base)
                };
                match base_ty {
                    Ty::Str => format!("velox_str_byte_at({}, {})", base_c, self.expr(index)),
                    Ty::List(inner) => format!(
                        "velox_list_{}_get({}, {})",
                        list_suffix(&inner),
                        base_c,
                        self.expr(index)
                    ),
                    _ => format!("velox_list_i64_get({}, {})", base_c, self.expr(index)),
                }
            }
            Expr::Slice(base, start, end, inclusive) => {
                let mut base_ty = self.expr_ty(base);
                let mut deref = false;
                while let Ty::Ref(inner) | Ty::MutRef(inner) = base_ty {
                    base_ty = *inner;
                    deref = true;
                }
                let base_c = if deref {
                    format!("(*({}))", self.expr(base))
                } else {
                    self.expr(base)
                };
                let e = self.expr(end);
                let end_expr = if *inclusive {
                    format!("(({}) + 1)", e)
                } else {
                    e
                };
                match base_ty {
                    Ty::List(inner) => format!(
                        "velox_list_{}_slice({}, {}, {})",
                        list_suffix(&inner),
                        base_c,
                        self.expr(start),
                        end_expr
                    ),
                    _ => format!(
                        "velox_str_slice({}, {}, {})",
                        base_c,
                        self.expr(start),
                        end_expr
                    ),
                }
            }
            Expr::Range {
                start,
                end,
                inclusive,
            } => format!(
                "((velox_range){{ .start = {}, .end = {}, .inclusive = {} }})",
                self.expr(start),
                self.expr(end),
                if *inclusive { "true" } else { "false" }
            ),
            Expr::Var(v) => c_var_name(v),
            Expr::Field(base, field) => {
                let bt = self.expr_ty(base);
                let op = if matches!(bt, Ty::Ref(_) | Ty::MutRef(_)) {
                    "->"
                } else {
                    "."
                };
                format!("({}){}{}", self.expr(base), op, c_field_name(field))
            }
            Expr::OptField(base, field) => {
                let base_ty = self.expr_ty(base);
                let field_ty = match &base_ty {
                    Ty::Option(inner) => match &**inner {
                        Ty::Struct(sname) => self
                            .struct_fields
                            .get(sname)
                            .and_then(|m| m.get(field))
                            .cloned()
                            .unwrap_or(Ty::I64),
                        _ => Ty::I64,
                    },
                    _ => Ty::I64,
                };
                let res_ty = if matches!(field_ty, Ty::Option(_)) {
                    field_ty.clone()
                } else {
                    Ty::Option(Box::new(field_ty.clone()))
                };
                let res_c = c_ty(&res_ty);
                let tmp = self.fresh_temp();
                let base_c = self.expr(base);
                let access = format!("{}.value.{}", tmp, c_field_name(field));
                let some_branch = if matches!(field_ty, Ty::Option(_)) {
                    access
                } else {
                    format!("(({}){{ .has_value = true, .value = {} }})", res_c, access)
                };
                format!(
                    "({{ {} {} = {}; {}.has_value ? {} : (({}){{ .has_value = false }}); }})",
                    c_ty(&base_ty),
                    tmp,
                    base_c,
                    tmp,
                    some_branch,
                    res_c
                )
            }
            Expr::NullCoalesce(lhs, rhs) => {
                let lt = self.expr_ty(lhs);
                let rt = self.expr_ty(rhs);
                let tmp = self.fresh_temp();
                let lhs_c = self.expr(lhs);
                match lt {
                    Ty::Option(ref inner) if **inner != Ty::Void => {
                        if rt == **inner {
                            let rhs_c = self.expr(rhs);
                            format!(
                                "({{ {} {} = {}; {}.has_value ? {}.value : {}; }})",
                                c_ty(&lt),
                                tmp,
                                lhs_c,
                                tmp,
                                tmp,
                                rhs_c
                            )
                        } else {
                            let rhs_c = self.coerce_expr(rhs, &lt);
                            format!(
                                "({{ {} {} = {}; {}.has_value ? {} : {}; }})",
                                c_ty(&lt),
                                tmp,
                                lhs_c,
                                tmp,
                                tmp,
                                rhs_c
                            )
                        }
                    }
                    _ => self.expr(rhs),
                }
            }
            Expr::StructInit(name, fields) => {
                let ftypes = self.struct_fields.get(name).cloned().unwrap_or_default();
                let values: Vec<String> = fields
                    .iter()
                    .map(|(n, e)| {
                        let val_c = if let Some(ft) = ftypes.get(n) {
                            self.coerce_expr(e, ft)
                        } else {
                            self.expr(e)
                        };
                        format!(".{} = {}", c_field_name(n), val_c)
                    })
                    .collect();
                format!("({}){{ {} }}", c_struct_name(name), values.join(", "))
            }
            Expr::Bin(l, op, r) => {
                let integer_arithmetic = self.expr_ty(l) == Ty::I64
                    && self.expr_ty(r) == Ty::I64
                    && matches!(
                        op,
                        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod
                    );

                let lo = self.expr(l);
                let ro = self.expr(r);

                if integer_arithmetic {
                    let helper = match op {
                        BinOp::Add => Some("velox_i64_add"),
                        BinOp::Sub => Some("velox_i64_sub"),
                        BinOp::Mul => Some("velox_i64_mul"),
                        BinOp::Div => Some("velox_i64_div"),
                        BinOp::Mod => Some("velox_i64_mod"),
                        _ => None,
                    };

                    if let Some(helper) = helper {
                        return format!("{}((int64_t)({}), (int64_t)({}))", helper, lo, ro);
                    }
                }

                if matches!(op, BinOp::Shl | BinOp::Shr) {
                    let helper = if matches!(op, BinOp::Shl) {
                        "velox_i64_shl"
                    } else {
                        "velox_i64_shr"
                    };
                    return format!("{}((int64_t)({}), (int64_t)({}))", helper, lo, ro);
                }

                let o = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Div => "/",
                    BinOp::Mod => "%",
                    BinOp::Eq => "==",
                    BinOp::Ne => "!=",
                    BinOp::Lt => "<",
                    BinOp::Gt => ">",
                    BinOp::Le => "<=",
                    BinOp::Ge => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                    BinOp::BitAnd => "&",
                    BinOp::BitOr => "|",
                    BinOp::BitXor => "^",
                    BinOp::Shl | BinOp::Shr => unreachable!("shifts handled above"),
                };
                format!("({} {} {})", lo, o, ro)
            }
            Expr::PythonCall {
                module,
                function,
                args,
            } => {
                let mut kinds = String::with_capacity(args.len());
                let mut f_vals = Vec::with_capacity(args.len());
                let mut i_vals = Vec::with_capacity(args.len());
                let mut setups = String::new();
                for arg in args {
                    let aty = self.expr_ty(arg);
                    let tmp = self.fresh_temp();
                    let ex = self.expr(arg);
                    if aty == Ty::I64 {
                        kinds.push('i');
                        setups.push_str(&format!("int64_t {tmp} = (int64_t)({ex}); "));
                        f_vals.push("0.0".to_string());
                        i_vals.push(tmp);
                    } else {
                        kinds.push('f');
                        setups.push_str(&format!("double {tmp} = (double)({ex}); "));
                        f_vals.push(tmp);
                        i_vals.push("0".to_string());
                    }
                }
                if f_vals.is_empty() {
                    f_vals.push("0.0".to_string());
                    i_vals.push("0".to_string());
                }
                let helper = if module == "cmath" {
                    "velox_py_call_str"
                } else {
                    "velox_py_call_f64"
                };
                let mod_c = self.c_str_literal(module);
                let fn_c = self.c_str_literal(function);
                format!(
                    "({{ {setups}{helper}({mod_c}, {fn_c}, {}, \"{kinds}\", (double[]){{{}}}, (int64_t[]){{{}}}); }})",
                    args.len(),
                    f_vals.join(", "),
                    i_vals.join(", "),
                    setups = setups,
                    helper = helper,
                    mod_c = mod_c,
                    fn_c = fn_c,
                    kinds = kinds,
                )
            }
            Expr::MethodCall(receiver, method, args) => {
                let recv_ty = self.expr_ty(receiver);
                let handle = self.expr(receiver);
                if let Ty::Result(ok_t, _) = &recv_ty {
                    return match method.as_str() {
                        "is_ok" => format!("(({}).is_ok)", handle),
                        "is_err" => format!("(!({}).is_ok)", handle),
                        "unwrap" => {
                            let tmp = self.fresh_temp();
                            format!(
                                "({{ {} {} = {}; if (!{}.is_ok) velox_panic(\"called unwrap() on Err\"); {}.data.ok_val; }})",
                                c_ty(&recv_ty),
                                tmp,
                                handle,
                                tmp,
                                tmp
                            )
                        }
                        "unwrap_err" => {
                            let tmp = self.fresh_temp();
                            format!(
                                "({{ {} {} = {}; if ({}.is_ok) velox_panic(\"called unwrap_err() on Ok\"); {}.data.err_val; }})",
                                c_ty(&recv_ty),
                                tmp,
                                handle,
                                tmp,
                                tmp
                            )
                        }
                        "unwrap_or" => {
                            let tmp = self.fresh_temp();
                            let def_c = self.coerce_expr(&args[0], ok_t);
                            format!(
                                "({{ {} {} = {}; {}.is_ok ? {}.data.ok_val : {}; }})",
                                c_ty(&recv_ty),
                                tmp,
                                handle,
                                tmp,
                                tmp,
                                def_c
                            )
                        }
                        _ => "0".into(),
                    };
                }
                if recv_ty == Ty::Range {
                    return match method.as_str() {
                        "contains" => {
                            format!("velox_range_contains({}, {})", handle, self.expr(&args[0]))
                        }
                        "len" => format!("velox_range_len({})", handle),
                        "start" => format!("({}).start", handle),
                        "end" => format!("({}).end", handle),
                        _ => "0".into(),
                    };
                }
                let elem_ty = match recv_ty {
                    Ty::List(inner) => *inner,
                    _ => Ty::I64,
                };
                let sfx = list_suffix(&elem_ty);
                match method.as_str() {
                    "push" => {
                        let value = self.coerce_expr(&args[0], &elem_ty);
                        format!("velox_list_{}_push({}, {})", sfx, handle, value)
                    }
                    "pop" => format!("velox_list_{}_pop({})", sfx, handle),
                    "contains" => {
                        let value = self.coerce_expr(&args[0], &elem_ty);
                        format!("velox_list_{}_contains({}, {})", sfx, handle, value)
                    }
                    "len" => format!("velox_list_{}_len({})", sfx, handle),
                    "remove" => {
                        let idx = self.expr(&args[0]);
                        format!("velox_list_{}_remove({}, {})", sfx, handle, idx)
                    }
                    "clear" => format!("velox_list_{}_clear({})", sfx, handle),
                    "sort" => format!("velox_list_{}_sort({})", sfx, handle),
                    "reverse" => format!("velox_list_{}_reverse({})", sfx, handle),
                    "insert" => {
                        let idx = self.expr(&args[0]);
                        let val = self.coerce_expr(&args[1], &elem_ty);
                        format!("velox_list_{}_insert({}, {}, {})", sfx, handle, idx, val)
                    }
                    _ => "0".into(),
                }
            }
            Expr::Call(n, args) => {
                let builtin = match n.as_str() {
                    "read_file" => Some(("velox_read_file", 1)),
                    "write_file" => Some(("velox_write_file", 2)),
                    "str_len" => Some(("velox_str_len", 1)),
                    "str_byte_at" => Some(("velox_str_byte_at", 2)),
                    "str_byte_at_fast" => Some(("velox_str_byte_at_fast", 3)),
                    "str_slice" => Some(("velox_str_slice", 3)),
                    "str_concat" => Some(("velox_str_concat", 2)),
                    "str_eq" => Some(("velox_str_eq", 2)),
                    "list_i64_new" => return "velox_list_i64_new()".into(),
                    "list_i64_push" => Some(("velox_list_i64_push", 2)),
                    "list_i64_get" => Some(("velox_list_i64_get", 2)),
                    "list_i64_set" => Some(("velox_list_i64_set", 3)),
                    "list_i64_len" => Some(("velox_list_i64_len", 1)),
                    "sleep_ms" => Some(("velox_sleep_ms", 1)),
                    _ => None,
                };
                if let Some((helper, count)) = builtin {
                    let values: Vec<String> = args
                        .iter()
                        .take(count)
                        .map(|arg| self.expr(&arg.value))
                        .collect();
                    let call = format!("{}({})", helper, values.join(", "));
                    return if n == "list_i64_push" || n == "list_i64_set" {
                        format!("({}, (void)0)", call)
                    } else {
                        call
                    };
                }

                if n == "assert" {
                    let cond = self.expr(&args[0].value);
                    let msg = if args.len() == 2 {
                        self.expr(&args[1].value)
                    } else {
                        "\"assertion failed\"".to_string()
                    };
                    return format!("(({}) ? (void)0 : velox_panic({}))", cond, msg);
                }
                if n == "panic" {
                    let msg = self.expr(&args[0].value);
                    return format!("velox_panic({})", msg);
                }
                if matches!(
                    n.as_str(),
                    "sqrt" | "sin" | "cos" | "tan" | "floor" | "ceil" | "fabs"
                ) {
                    let v = self.expr(&args[0].value);
                    return format!("{}((double)({}))", n, v);
                }
                if n == "pow" {
                    let a = self.expr(&args[0].value);
                    let b = self.expr(&args[1].value);
                    return format!("pow((double)({}), (double)({}))", a, b);
                }
                if n == "tensor_sum" {
                    let t = self.expr(&args[0].value);
                    return format!("({{ int64_t _t = {}; int64_t _len = velox_list_f64_len(_t); double _s = 0.0; for (int64_t _i = 0; _i < _len; _i++) _s += velox_list_f64_get(_t, _i); _s; }})", t);
                }
                if n == "tensor_mean" {
                    let t = self.expr(&args[0].value);
                    return format!("({{ int64_t _t = {}; int64_t _len = velox_list_f64_len(_t); double _s = 0.0; for (int64_t _i = 0; _i < _len; _i++) _s += velox_list_f64_get(_t, _i); (_len > 0) ? (_s / (double)_len) : 0.0; }})", t);
                }
                if n == "tensor_dot" {
                    let a = self.expr(&args[0].value);
                    let b = self.expr(&args[1].value);
                    return format!("({{ int64_t _a = {}; int64_t _b = {}; int64_t _la = velox_list_f64_len(_a); int64_t _lb = velox_list_f64_len(_b); if (_la != _lb) velox_panic(\"tensor dimension mismatch\"); double _s = 0.0; for (int64_t _i = 0; _i < _la; _i++) _s += velox_list_f64_get(_a, _i) * velox_list_f64_get(_b, _i); _s; }})", a, b);
                }
                if n == "tensor_scale" {
                    let t = self.expr(&args[0].value);
                    let f = self.expr(&args[1].value);
                    return format!("({{ int64_t _t = {}; double _f = (double)({}); int64_t _len = velox_list_f64_len(_t); int64_t _out = velox_list_f64_new(); for (int64_t _i = 0; _i < _len; _i++) velox_list_f64_push(_out, velox_list_f64_get(_t, _i) * _f); _out; }})", t, f);
                }
                if matches!(n.as_str(), "tensor_add" | "tensor_sub" | "tensor_mul") {
                    let a = self.expr(&args[0].value);
                    let b = self.expr(&args[1].value);
                    let op = match n.as_str() {
                        "tensor_add" => "+",
                        "tensor_sub" => "-",
                        _ => "*",
                    };
                    return format!("({{ int64_t _a = {}; int64_t _b = {}; int64_t _la = velox_list_f64_len(_a); int64_t _lb = velox_list_f64_len(_b); if (_la != _lb) velox_panic(\"tensor dimension mismatch\"); int64_t _out = velox_list_f64_new(); for (int64_t _i = 0; _i < _la; _i++) velox_list_f64_push(_out, velox_list_f64_get(_a, _i) {} velox_list_f64_get(_b, _i)); _out; }})", a, b, op);
                }
                if n == "tensor_relu" {
                    let t = self.expr(&args[0].value);
                    return format!("({{ int64_t _t = {}; int64_t _len = velox_list_f64_len(_t); int64_t _out = velox_list_f64_new(); for (int64_t _i = 0; _i < _len; _i++) {{ double _v = velox_list_f64_get(_t, _i); velox_list_f64_push(_out, _v > 0.0 ? _v : 0.0); }} _out; }})", t);
                }
                if n == "tensor_sigmoid" {
                    let t = self.expr(&args[0].value);
                    return format!("({{ int64_t _t = {}; int64_t _len = velox_list_f64_len(_t); int64_t _out = velox_list_f64_new(); for (int64_t _i = 0; _i < _len; _i++) {{ double _v = velox_list_f64_get(_t, _i); velox_list_f64_push(_out, 1.0 / (1.0 + exp(-_v))); }} _out; }})", t);
                }
                if n == "tensor_argmax" {
                    let t = self.expr(&args[0].value);
                    return format!("({{ int64_t _t = {}; int64_t _len = velox_list_f64_len(_t); if (_len <= 0) velox_panic(\"tensor_argmax on empty tensor\"); int64_t _best = 0; double _bv = velox_list_f64_get(_t, 0); for (int64_t _i = 1; _i < _len; _i++) {{ double _v = velox_list_f64_get(_t, _i); if (_v > _bv) {{ _bv = _v; _best = _i; }} }} _best; }})", t);
                }
                if n == "tensor_zeros" {
                    let cnt = self.expr(&args[0].value);
                    return format!("({{ int64_t _n = ({}); if (_n < 0) velox_panic(\"tensor_zeros size must be >= 0\"); int64_t _out = velox_list_f64_new(); for (int64_t _i = 0; _i < _n; _i++) velox_list_f64_push(_out, 0.0); _out; }})", cnt);
                }
                if n == "tensor_softmax" {
                    let t = self.expr(&args[0].value);
                    return format!("({{ int64_t _t = {}; int64_t _len = velox_list_f64_len(_t); if (_len <= 0) velox_panic(\"tensor_softmax on empty tensor\"); double _mx = velox_list_f64_get(_t, 0); for (int64_t _i = 1; _i < _len; _i++) {{ double _v = velox_list_f64_get(_t, _i); if (_v > _mx) _mx = _v; }} int64_t _out = velox_list_f64_new(); double _sum = 0.0; for (int64_t _i = 0; _i < _len; _i++) {{ double _e = exp(velox_list_f64_get(_t, _i) - _mx); _sum += _e; velox_list_f64_push(_out, _e); }} for (int64_t _i = 0; _i < _len; _i++) velox_list_f64_set(_out, _i, velox_list_f64_get(_out, _i) / _sum); _out; }})", t);
                }
                if n == "tensor_norm" {
                    let t = self.expr(&args[0].value);
                    return format!("({{ int64_t _t = {}; int64_t _len = velox_list_f64_len(_t); double _sq = 0.0; for (int64_t _i = 0; _i < _len; _i++) {{ double _v = velox_list_f64_get(_t, _i); _sq += _v * _v; }} double _nm = sqrt(_sq); int64_t _out = velox_list_f64_new(); for (int64_t _i = 0; _i < _len; _i++) velox_list_f64_push(_out, _nm > 0.0 ? (velox_list_f64_get(_t, _i) / _nm) : 0.0); _out; }})", t);
                }
                if n == "tensor_cosine_sim" {
                    let a = self.expr(&args[0].value);
                    let b = self.expr(&args[1].value);
                    return format!("({{ int64_t _a = {}; int64_t _b = {}; int64_t _la = velox_list_f64_len(_a); int64_t _lb = velox_list_f64_len(_b); if (_la != _lb) velox_panic(\"tensor dimension mismatch\"); double _dot = 0.0, _na = 0.0, _nb = 0.0; for (int64_t _i = 0; _i < _la; _i++) {{ double _va = velox_list_f64_get(_a, _i); double _vb = velox_list_f64_get(_b, _i); _dot += _va * _vb; _na += _va * _va; _nb += _vb * _vb; }} double _den = sqrt(_na) * sqrt(_nb); (_den > 0.0) ? (_dot / _den) : 0.0; }})", a, b);
                }
                if n == "tensor_clip" {
                    let t = self.expr(&args[0].value);
                    let lo = self.expr(&args[1].value);
                    let hi = self.expr(&args[2].value);
                    return format!("({{ int64_t _t = {}; double _lo = (double)({}); double _hi = (double)({}); int64_t _len = velox_list_f64_len(_t); int64_t _out = velox_list_f64_new(); for (int64_t _i = 0; _i < _len; _i++) {{ double _v = velox_list_f64_get(_t, _i); if (_v < _lo) _v = _lo; if (_v > _hi) _v = _hi; velox_list_f64_push(_out, _v); }} _out; }})", t, lo, hi);
                }
                if n == "tensor_randn" {
                    let cnt = self.expr(&args[0].value);
                    return format!("({{ int64_t _n = ({}); if (_n < 0) velox_panic(\"tensor_randn size must be >= 0\"); int64_t _out = velox_list_f64_new(); for (int64_t _i = 0; _i < _n; _i++) {{ double _u1 = ((double)rand() + 1.0) / ((double)RAND_MAX + 2.0); double _u2 = ((double)rand() + 1.0) / ((double)RAND_MAX + 2.0); double _z = sqrt(-2.0 * log(_u1)) * cos(6.283185307179586 * _u2); velox_list_f64_push(_out, _z); }} _out; }})", cnt);
                }
                if n == "matmul" {
                    let a = self.expr(&args[0].value);
                    let b = self.expr(&args[1].value);
                    let m = self.expr(&args[2].value);
                    let k = self.expr(&args[3].value);
                    let nn = self.expr(&args[4].value);
                    return format!("({{ int64_t _a = {}; int64_t _b = {}; int64_t _m = ({}); int64_t _k = ({}); int64_t _n = ({}); if (_m <= 0 || _k <= 0 || _n <= 0) velox_panic(\"matmul dimensions must be > 0\"); int64_t _mk = 0, _kn = 0, _mn = 0; if (__builtin_mul_overflow(_m, _k, &_mk) || __builtin_mul_overflow(_k, _n, &_kn) || __builtin_mul_overflow(_m, _n, &_mn) || (uint64_t)_mn > SIZE_MAX / sizeof(double)) velox_panic(\"matmul dimension overflow\"); if (velox_list_f64_len(_a) != _mk || velox_list_f64_len(_b) != _kn) velox_panic(\"matmul dimension mismatch\"); double *_cbuf = (double*)calloc((size_t)_mn, sizeof(double)); if (!_cbuf) velox_runtime_fail(\"oom in matmul\"); _Pragma(\"omp parallel for\") for (int64_t _r = 0; _r < _m; _r++) {{ for (int64_t _c = 0; _c < _n; _c++) {{ double _acc = 0.0; for (int64_t _j = 0; _j < _k; _j++) _acc += velox_list_f64_get(_a, _r * _k + _j) * velox_list_f64_get(_b, _j * _n + _c); _cbuf[_r * _n + _c] = _acc; }} }} int64_t _out = velox_list_f64_from_array((size_t)_mn, _cbuf); free(_cbuf); _out; }})", a, b, m, k, nn);
                }
                if n == "mse_loss" {
                    let a = self.expr(&args[0].value);
                    let b = self.expr(&args[1].value);
                    return format!("({{ int64_t _a = {}; int64_t _b = {}; int64_t _la = velox_list_f64_len(_a); int64_t _lb = velox_list_f64_len(_b); if (_la != _lb || _la == 0) velox_panic(\"mse_loss dimension mismatch\"); double _s = 0.0; for (int64_t _i = 0; _i < _la; _i++) {{ double _d = velox_list_f64_get(_a, _i) - velox_list_f64_get(_b, _i); _s += _d * _d; }} _s / (double)_la; }})", a, b);
                }
                if n == "cross_entropy" {
                    let p = self.expr(&args[0].value);
                    let t = self.expr(&args[1].value);
                    return format!("({{ int64_t _p = {}; int64_t _t = {}; int64_t _lp = velox_list_f64_len(_p); int64_t _lt = velox_list_f64_len(_t); if (_lp != _lt || _lp == 0) velox_panic(\"cross_entropy dimension mismatch\"); double _s = 0.0; for (int64_t _i = 0; _i < _lp; _i++) {{ double _pi = velox_list_f64_get(_p, _i); if (_pi < 1e-15) _pi = 1e-15; _s -= velox_list_f64_get(_t, _i) * log(_pi); }} _s; }})", p, t);
                }
                if n == "rand_seed" {
                    let s = self.expr(&args[0].value);
                    return format!("srand((unsigned int)({}))", s);
                }
                if n == "rand_int" {
                    let lo = self.expr(&args[0].value);
                    let hi = self.expr(&args[1].value);
                    return format!("({{ int64_t _lo = {}; int64_t _hi = {}; (_hi <= _lo) ? _lo : (_lo + (int64_t)(rand() % (_hi - _lo + 1))); }})", lo, hi);
                }
                if n == "rand_float" {
                    return "((double)rand() / (double)RAND_MAX)".to_string();
                }
                if is_stdlib_rt_fn(n) {
                    let c_args: Vec<String> = args.iter().map(|a| self.expr(&a.value)).collect();
                    return format!("vx_{}({})", n, c_args.join(", "));
                }
                if n == "time_unix_ms" {
                    return "({ struct timespec _ut; clock_gettime(CLOCK_REALTIME, &_ut); (int64_t)_ut.tv_sec * 1000LL + (int64_t)(_ut.tv_nsec / 1000000LL); })".to_string();
                }
                if n == "str_trim" {
                    let s = self.expr(&args[0].value);
                    return format!(
                        "({{ const char *_ts = ({}); if (!_ts) _ts = \"\"; while (*_ts == ' ' || *_ts == '\\t' || *_ts == '\\n' || *_ts == '\\r') _ts++; size_t _tl = strlen(_ts); while (_tl > 0 && (_ts[_tl-1] == ' ' || _ts[_tl-1] == '\\t' || _ts[_tl-1] == '\\n' || _ts[_tl-1] == '\\r')) _tl--; char *_tb = (char *)malloc(_tl + 1); if (_tb) {{ memcpy(_tb, _ts, _tl); _tb[_tl] = '\\0'; }} (velox_str)(_tb ? _tb : \"\"); }})",
                        s
                    );
                }
                if n == "path_basename" {
                    let p = self.expr(&args[0].value);
                    return format!(
                        "({{ const char *_ps = ({}); if (!_ps) _ps = \"\"; const char *_sl = strrchr(_ps, '/'); _sl ? (_sl + 1) : _ps; }})",
                        p
                    );
                }
                if n == "regex_match" {
                    let pat = self.expr(&args[0].value);
                    let txt = self.expr(&args[1].value);
                    return format!("velox_regex_match({}, {})", pat, txt);
                }
                if n == "uuid_v4" {
                    return "({ char *_ub = (char *)malloc(37); static _Atomic uint64_t _useed = 0; uint64_t _r1 = (uint64_t)time(NULL) ^ ((uint64_t)rand() << 32) ^ (atomic_fetch_add(&_useed, 1ULL) * 0x9E3779B97F4A7C15ULL); uint64_t _r2 = ((uint64_t)rand() << 31) ^ (uint64_t)clock() ^ (_r1 >> 17); if (_ub) { unsigned char _b[16]; for (int _i = 0; _i < 8; _i++) { _b[_i] = (unsigned char)(_r1 >> (_i * 8)); _b[_i+8] = (unsigned char)(_r2 >> (_i * 8)); } _b[6] = (_b[6] & 0x0Fu) | 0x40u; _b[8] = (_b[8] & 0x3Fu) | 0x80u; snprintf(_ub, 37, \"%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x\", _b[0],_b[1],_b[2],_b[3],_b[4],_b[5],_b[6],_b[7],_b[8],_b[9],_b[10],_b[11],_b[12],_b[13],_b[14],_b[15]); } (velox_str)(_ub ? _ub : \"\"); })".to_string();
                }
                if n == "base64_encode" {
                    let s = self.expr(&args[0].value);
                    return format!(
                        "({{ static const char _bt[] = \"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/\"; const unsigned char *_bs = (const unsigned char *)({}); size_t _bl = _bs ? strlen((const char *)_bs) : 0; size_t _ol = ((_bl + 2) / 3) * 4; char *_bo = (char *)malloc(_ol + 1); size_t _bi = 0, _bj = 0; if (_bo && _bs) while (_bi < _bl) {{ uint32_t _o = (uint32_t)_bs[_bi++] << 16; if (_bi < _bl) _o |= (uint32_t)_bs[_bi++] << 8; if (_bi < _bl) _o |= (uint32_t)_bs[_bi++]; _bo[_bj++] = _bt[(_o >> 18) & 63]; _bo[_bj++] = _bt[(_o >> 12) & 63]; _bo[_bj++] = _bt[(_o >> 6) & 63]; _bo[_bj++] = _bt[_o & 63]; }} if (_bo) {{ if (_bl % 3 == 1) {{ _bo[_ol-1] = '='; _bo[_ol-2] = '='; }} else if (_bl % 3 == 2) {{ _bo[_ol-1] = '='; }} _bo[_ol] = '\\0'; }} (velox_str)(_bo ? _bo : \"\"); }})",
                        s
                    );
                }
                if n == "os_name" {
                    return "({ const char *_on = \"unknown\";\n#ifdef __APPLE__\n_on = \"macos\";\n#elif defined(__linux__)\n_on = \"linux\";\n#elif defined(_WIN32)\n_on = \"windows\";\n#endif\n_on; })".to_string();
                }
                if n == "dbg" {
                    let t = self.expr_ty(&args[0].value);
                    let v = self.expr(&args[0].value);
                    let ct = c_ty(&t);
                    return match t {
                        Ty::I64 => format!("({{ {ct} _dv = ({v}); printf(\"[dbg] %lld\\n\", (long long)_dv); _dv; }})"),
                        Ty::F64 => format!("({{ {ct} _dv = ({v}); printf(\"[dbg] %.17g\\n\", _dv); _dv; }})"),
                        Ty::Bool => format!("({{ {ct} _dv = ({v}); printf(\"[dbg] %s\\n\", _dv ? \"true\" : \"false\"); _dv; }})"),
                        Ty::Str => format!("({{ {ct} _dv = ({v}); printf(\"[dbg] %s\\n\", _dv ? _dv : \"\"); _dv; }})"),
                        _ => v,
                    };
                }
                if n == "env_get" {
                    let k = self.expr(&args[0].value);
                    return format!("({{ const char *_ev = getenv({}); _ev ? _ev : \"\"; }})", k);
                }
                if n == "hash_fnv1a" {
                    let s = self.expr(&args[0].value);
                    return format!(
                        "({{ const unsigned char *_hs = (const unsigned char *)({}); uint64_t _hv = 14695981039346656037ULL; if (_hs) while (*_hs) {{ _hv ^= (uint64_t)(*_hs++); _hv *= 1099511628211ULL; }} (int64_t)_hv; }})",
                        s
                    );
                }
                if n == "url_encode" {
                    let s = self.expr(&args[0].value);
                    return format!(
                        "({{ const unsigned char *_us = (const unsigned char *)({}); size_t _ul = _us ? strlen((const char *)_us) : 0; char *_ub = (char *)malloc(_ul * 3 + 1); static const char _hx[] = \"0123456789ABCDEF\"; size_t _uo = 0; if (_ub && _us) for (size_t _ui = 0; _ui < _ul; _ui++) {{ unsigned char _c = _us[_ui]; if ((_c >= 'A' && _c <= 'Z') || (_c >= 'a' && _c <= 'z') || (_c >= '0' && _c <= '9') || _c == '-' || _c == '_' || _c == '.' || _c == '~') _ub[_uo++] = (char)_c; else {{ _ub[_uo++] = '%'; _ub[_uo++] = _hx[_c >> 4]; _ub[_uo++] = _hx[_c & 15]; }} }} if (_ub) _ub[_uo] = '\\0'; (velox_str)(_ub ? _ub : \"\"); }})",
                        s
                    );
                }
                if n == "fs_exists" {
                    let p = self.expr(&args[0].value);
                    return format!("({{ struct stat _st; stat({}, &_st) == 0; }})", p);
                }
                if n == "fs_remove" {
                    let p = self.expr(&args[0].value);
                    return format!("(remove({}) == 0)", p);
                }
                if n == "fs_mkdir" {
                    let p = self.expr(&args[0].value);
                    return format!("(mkdir({}, 0755) == 0)", p);
                }
                if n == "fs_read" {
                    let p = self.expr(&args[0].value);
                    let rty = result_c_name(&Ty::Str, &Ty::Str);
                    return format!(
                        "({{ {} _r; FILE *_f = fopen({}, \"rb\"); if (!_f) {{ _r.is_ok = false; _r.data.err_val = \"failed to open file\"; }} else {{ if (fseek(_f, 0, SEEK_END) != 0) {{ _r.is_ok = false; _r.data.err_val = \"seek failed\"; }} else {{ long _sz = ftell(_f); if (_sz < 0 || fseek(_f, 0, SEEK_SET) != 0) {{ _r.is_ok = false; _r.data.err_val = \"ftell failed\"; }} else {{ char *_buf = (char*)malloc((size_t)_sz + 1); if (_buf) {{ size_t _n = fread(_buf, 1, (size_t)_sz, _f); _buf[_n] = '\\0'; _r.is_ok = true; _r.data.ok_val = _buf; }} else {{ _r.is_ok = false; _r.data.err_val = \"oom\"; }} }} }} fclose(_f); }} _r; }})",
                        rty, p
                    );
                }
                if n == "fs_write" {
                    let p = self.expr(&args[0].value);
                    let c = self.expr(&args[1].value);
                    let rty = result_c_name(&Ty::I64, &Ty::Str);
                    return format!(
                        "({{ {} _r; FILE *_f = fopen({}, \"wb\"); if (!_f) {{ _r.is_ok = false; _r.data.err_val = \"failed to open file for write\"; }} else {{ const char *_s = {}; size_t _len = strlen(_s); size_t _w = fwrite(_s, 1, _len, _f); fclose(_f); _r.is_ok = true; _r.data.ok_val = (int64_t)_w; }} _r; }})",
                        rty, p, c
                    );
                }
                if n == "json_stringify_kv" {
                    let k = self.expr(&args[0].value);
                    let v = self.expr(&args[1].value);
                    return format!(
                        "({{ const char *_k = {}; const char *_v = {}; size_t _cap = strlen(_k) + strlen(_v) + 16; char *_out = (char*)malloc(_cap); if (!_out) velox_runtime_fail(\"oom in json_stringify_kv\"); snprintf(_out, _cap, \"{{\\\"%s\\\":\\\"%s\\\"}}\", _k, _v); (velox_str)_out; }})",
                        k, v
                    );
                }
                if n == "json_get_str" {
                    let j = self.expr(&args[0].value);
                    let k = self.expr(&args[1].value);
                    let rty = result_c_name(&Ty::Str, &Ty::Str);
                    return format!(
                        "({{ {} _r; const char *_j = {}; const char *_k = {}; char _pat[256]; snprintf(_pat, sizeof(_pat), \"\\\"%s\\\"\", _k); const char *_p = strstr(_j, _pat); if (!_p) {{ _r.is_ok = false; _r.data.err_val = \"key not found\"; }} else {{ _p = strchr(_p + strlen(_pat), ':'); while (_p && (*_p == ':' || *_p == ' ' || *_p == '\\t')) _p++; if (!_p || *_p != '\"') {{ _r.is_ok = false; _r.data.err_val = \"expected string\"; }} else {{ _p++; const char *_e = strchr(_p, '\"'); if (!_e) {{ _r.is_ok = false; _r.data.err_val = \"unterminated string\"; }} else {{ size_t _len = (size_t)(_e - _p); char *_val = (char*)malloc(_len + 1); if (!_val) velox_runtime_fail(\"oom in json_get_str\"); memcpy(_val, _p, _len); _val[_len] = '\\0'; _r.is_ok = true; _r.data.ok_val = _val; }} }} }} _r; }})",
                        rty, j, k
                    );
                }
                if n == "json_get_int" {
                    let j = self.expr(&args[0].value);
                    let k = self.expr(&args[1].value);
                    let rty = result_c_name(&Ty::I64, &Ty::Str);
                    return format!(
                        "({{ {} _r; const char *_j = {}; const char *_k = {}; char _pat[256]; snprintf(_pat, sizeof(_pat), \"\\\"%s\\\"\", _k); const char *_p = strstr(_j, _pat); if (!_p) {{ _r.is_ok = false; _r.data.err_val = \"key not found\"; }} else {{ _p = strchr(_p + strlen(_pat), ':'); while (_p && (*_p == ':' || *_p == ' ' || *_p == '\\t')) _p++; if (!_p || ((*_p < '0' || *_p > '9') && *_p != '-')) {{ _r.is_ok = false; _r.data.err_val = \"expected int\"; }} else {{ _r.is_ok = true; _r.data.ok_val = strtoll(_p, NULL, 10); }} }} _r; }})",
                        rty, j, k
                    );
                }
                if n == "json_get_bool" {
                    let j = self.expr(&args[0].value);
                    let k = self.expr(&args[1].value);
                    let rty = result_c_name(&Ty::Bool, &Ty::Str);
                    return format!(
                        "({{ {} _r; const char *_j = {}; const char *_k = {}; char _pat[256]; snprintf(_pat, sizeof(_pat), \"\\\"%s\\\"\", _k); const char *_p = strstr(_j, _pat); if (!_p) {{ _r.is_ok = false; _r.data.err_val = \"key not found\"; }} else {{ _p = strchr(_p + strlen(_pat), ':'); while (_p && (*_p == ':' || *_p == ' ' || *_p == '\\t')) _p++; if (_p && strncmp(_p, \"true\", 4) == 0) {{ _r.is_ok = true; _r.data.ok_val = true; }} else if (_p && strncmp(_p, \"false\", 5) == 0) {{ _r.is_ok = true; _r.data.ok_val = false; }} else {{ _r.is_ok = false; _r.data.err_val = \"expected bool\"; }} }} _r; }})",
                        rty, j, k
                    );
                }
                if n == "format" {
                    let fmt_s = self.expr(&args[0].value);
                    let mut code = format!("({{ const char *_fmt = {}; size_t _cap = strlen(_fmt) + 256; char *_buf = (char*)malloc(_cap); if (!_buf) velox_runtime_fail(\"oom in format\"); size_t _pos = 0; const char *_p = _fmt; ", fmt_s);
                    for a in args.iter().skip(1) {
                        let at = self.expr_ty(&a.value);
                        let av = self.expr(&a.value);
                        let fmt_arg = match at {
                            Ty::I64 => format!("char _tmp[64]; snprintf(_tmp, sizeof(_tmp), \"%lld\", (long long)({}));", av),
                            Ty::F64 => format!("char _tmp[64]; snprintf(_tmp, sizeof(_tmp), \"%.17g\", (double)({}));", av),
                            Ty::Bool => format!("const char *_tmp = ({}) ? \"true\" : \"false\";", av),
                            Ty::Str => format!("const char *_tmp = {};", av),
                            _ => "const char *_tmp = \"\";".to_string(),
                        };
                        code.push_str(&format!(
                            "{{ const char *_ph = strstr(_p, \"{{}}\"); if (_ph) {{ size_t _pre = (size_t)(_ph - _p); while (_pos + _pre + 1 >= _cap) {{ _cap *= 2; char *_nb = (char*)realloc(_buf, _cap); if (!_nb) velox_runtime_fail(\"oom in format\"); _buf = _nb; }} memcpy(_buf + _pos, _p, _pre); _pos += _pre; _p = _ph + 2; {} size_t _tlen = strlen(_tmp); while (_pos + _tlen + 1 >= _cap) {{ _cap *= 2; char *_nb = (char*)realloc(_buf, _cap); if (!_nb) velox_runtime_fail(\"oom in format\"); _buf = _nb; }} memcpy(_buf + _pos, _tmp, _tlen); _pos += _tlen; }} }} ",
                            fmt_arg
                        ));
                    }
                    code.push_str("size_t _rem = strlen(_p); while (_pos + _rem + 1 >= _cap) { _cap *= 2; char *_nb = (char*)realloc(_buf, _cap); if (!_nb) velox_runtime_fail(\"oom in format\"); _buf = _nb; } memcpy(_buf + _pos, _p, _rem); _pos += _rem; _buf[_pos] = '\\0'; (velox_str)_buf; })");
                    return code;
                }
                if n == "map_new" {
                    return "velox_hm_new()".to_string();
                }
                if n == "map_set" {
                    let m = self.expr(&args[0].value);
                    let k = self.expr(&args[1].value);
                    let v = self.expr(&args[2].value);
                    return format!("velox_hm_set({}, {}, {})", m, k, v);
                }
                if n == "map_get" {
                    let m = self.expr(&args[0].value);
                    let k = self.expr(&args[1].value);
                    let rty = result_c_name(&Ty::I64, &Ty::Str);
                    return format!(
                        "({{ {} _r; _r.is_ok = false; _r.data.err_val = \"key not found\"; velox_hashmap *_m = {}; const char *_k = {}; for (size_t _i = 0; _i < _m->len; _i++) {{ if (strcmp(_m->entries[_i].key, _k) == 0) {{ _r.is_ok = true; _r.data.ok_val = _m->entries[_i].val; break; }} }} _r; }})",
                        rty, m, k
                    );
                }
                if n == "map_has" {
                    let m = self.expr(&args[0].value);
                    let k = self.expr(&args[1].value);
                    return format!("velox_hm_has({}, {})", m, k);
                }
                if n == "map_remove" {
                    let m = self.expr(&args[0].value);
                    let k = self.expr(&args[1].value);
                    return format!("velox_hm_remove({}, {})", m, k);
                }
                if n == "map_len" {
                    let m = self.expr(&args[0].value);
                    return format!("((int64_t)({})->len)", m);
                }
                if n == "set_new" {
                    return "velox_hs_new()".to_string();
                }
                if n == "set_insert" {
                    let s = self.expr(&args[0].value);
                    let v = self.expr(&args[1].value);
                    return format!("velox_hs_insert({}, {})", s, v);
                }
                if n == "set_contains" {
                    let s = self.expr(&args[0].value);
                    let v = self.expr(&args[1].value);
                    return format!("velox_hs_contains({}, {})", s, v);
                }
                if n == "set_remove" {
                    let s = self.expr(&args[0].value);
                    let v = self.expr(&args[1].value);
                    return format!("velox_hs_remove({}, {})", s, v);
                }
                if n == "set_len" {
                    let s = self.expr(&args[0].value);
                    return format!("((int64_t)({})->len)", s);
                }
                if n == "print" || n == "println" || n == "write" {
                    let Some(a) = args.first() else {
                        return "(void)0".into();
                    };
                    let at = self.expr_ty(&a.value);
                    let value = self.expr(&a.value);
                    let newline = if n == "write" { "" } else { "\\n" };

                    return match at {
                        Ty::I64 => format!("printf(\"%lld{}\", (long long)({}))", newline, value),
                        Ty::F64 => format!("printf(\"%.17g{}\", (double)({}))", newline, value),
                        Ty::Bool => format!(
                            "printf(\"%s{}\", ({} ? \"true\" : \"false\"))",
                            newline, value
                        ),
                        Ty::Str => format!("printf(\"%s{}\", {})", newline, value),
                        Ty::Any => format!("velox_any_print({}, \"{}\")", value, newline),
                        Ty::Union(ref vs) => {
                            let tmp = self.fresh_temp();
                            let mut out = format!(
                                "({{ {} {} = {}; switch ({}.tag) {{ ",
                                c_ty(&at),
                                tmp,
                                value,
                                tmp
                            );
                            for (i, vty) in vs.iter().enumerate() {
                                let p = match vty {
                                    Ty::I64 => format!(
                                        "printf(\"%lld{}\", (long long){}.data.v{})",
                                        newline, tmp, i
                                    ),
                                    Ty::F64 => format!(
                                        "printf(\"%.17g{}\", (double){}.data.v{})",
                                        newline, tmp, i
                                    ),
                                    Ty::Bool => format!(
                                        "printf(\"%s{}\", {}.data.v{} ? \"true\" : \"false\")",
                                        newline, tmp, i
                                    ),
                                    Ty::Str => {
                                        format!("printf(\"%s{}\", {}.data.v{})", newline, tmp, i)
                                    }
                                    _ => "(void)0".into(),
                                };
                                out.push_str(&format!("case {}: {}; break; ", i, p));
                            }
                            out.push_str("} })");
                            out
                        }
                        _ => format!("(void)({})", value),
                    };
                }

                if args.iter().any(|a| a.spread) {
                    let fixed_count = args.len() - 1;
                    let total_params = self.fn_defs.get(n).map(|p| p.len()).unwrap_or(fixed_count);
                    let rem = total_params.saturating_sub(fixed_count);
                    let mut fixed_c: Vec<String> = args[..fixed_count]
                        .iter()
                        .map(|a| self.expr(&a.value))
                        .collect();
                    let spread_elem = match self.expr_ty(&args[fixed_count].value) {
                        Ty::List(inner) => *inner,
                        _ => Ty::I64,
                    };
                    let sfx = list_suffix(&spread_elem);
                    let sp = self.fresh_temp();
                    let sp_expr = self.expr(&args[fixed_count].value);
                    for i in 0..rem {
                        fixed_c.push(format!("velox_list_{}_get({}, {})", sfx, sp, i));
                    }
                    return format!(
                        "({{ int64_t {sp} = {sp_expr}; if (velox_list_{sfx}_len({sp}) != {rem}) velox_runtime_fail(\"spread argument length mismatch\"); {fn_name}({args}); }})",
                        sp = sp,
                        sp_expr = sp_expr,
                        sfx = sfx,
                        rem = rem,
                        fn_name = self.c_fn_name(n),
                        args = fixed_c.join(", ")
                    );
                }

                let meta = self.fn_defs.get(n).cloned();
                let needs_binding = args.iter().any(|a| a.name.is_some())
                    || meta.as_ref().map(|m| args.len() < m.len()).unwrap_or(false);

                if needs_binding {
                    if let Some(params) = meta {
                        let mut ordered: Vec<Option<Expr>> = vec![None; params.len()];
                        let mut pos = 0usize;
                        for arg in args {
                            if let Some(ref aname) = arg.name {
                                if let Some(idx) = params.iter().position(|(pn, _, _)| pn == aname)
                                {
                                    ordered[idx] = Some(arg.value.clone());
                                }
                            } else {
                                if pos < params.len() {
                                    ordered[pos] = Some(arg.value.clone());
                                }
                                pos += 1;
                            }
                        }
                        let saved = self.var_ty.clone();
                        let tid = self.temp_counter;
                        self.temp_counter += 1;
                        let mut stmts = String::new();
                        for (idx, (_, pty, _)) in params.iter().enumerate() {
                            if let Some(ref val_expr) = ordered[idx] {
                                let c_val = self.coerce_expr(val_expr, pty);
                                stmts.push_str(&format!(
                                    "{} _vcarg_{}_{} = {}; ",
                                    c_ty(pty),
                                    tid,
                                    idx,
                                    c_val
                                ));
                            }
                        }
                        let mut call_args = Vec::with_capacity(params.len());
                        for (idx, (pname, pty, def_opt)) in params.iter().enumerate() {
                            let c_val = if ordered[idx].is_some() {
                                format!("_vcarg_{}_{}", tid, idx)
                            } else {
                                self.coerce_expr(def_opt.as_ref().expect("validated default"), pty)
                            };
                            let alias = c_var_name(pname);
                            stmts.push_str(&format!("{} {} = {}; ", c_ty(pty), alias, c_val));
                            self.var_ty.insert(pname.clone(), pty.clone());
                            call_args.push(alias);
                        }
                        self.var_ty = saved;
                        return format!(
                            "({{ {}{}({}); }})",
                            stmts,
                            self.c_fn_name(n),
                            call_args.join(", ")
                        );
                    }
                }

                let a: Vec<String> = if let Some(params) = meta {
                    args.iter()
                        .enumerate()
                        .map(|(i, a)| {
                            if let Some((_, pty, _)) = params.get(i) {
                                self.coerce_expr(&a.value, pty)
                            } else {
                                self.expr(&a.value)
                            }
                        })
                        .collect()
                } else {
                    args.iter().map(|a| self.expr(&a.value)).collect()
                };
                format!("{}({})", self.c_fn_name(n), a.join(", "))
            }
        }
    }

    fn emit_foreign_input_json(&mut self, env_args: &[(String, Expr)], buf_var: &str) -> String {
        let mut s = format!("velox_jbuf_t {buf_var}; velox_jbuf_init(&{buf_var}); velox_jbuf_ch(&{buf_var}, '{{'); ");
        for (idx, (k, expr)) in env_args.iter().enumerate() {
            if idx > 0 {
                s.push_str(&format!("velox_jbuf_ch(&{buf_var}, ','); "));
            }
            let k_esc = escape_c_string(k);
            s.push_str(&format!(
                "velox_jbuf_str(&{buf_var}, \"{k_esc}\"); velox_jbuf_ch(&{buf_var}, ':'); "
            ));
            let vt = self.expr_ty(expr);
            let vc = self.expr(expr);
            s.push_str(&self.emit_json_encode_val(buf_var, &vt, &vc));
        }
        s.push_str(&format!("velox_jbuf_ch(&{buf_var}, '}}'); "));
        s
    }

    fn emit_json_encode_val(&mut self, buf_var: &str, ty: &Ty, val_expr: &str) -> String {
        match ty {
            Ty::I64 => format!("velox_jbuf_i64(&{buf_var}, ({val_expr})); "),
            Ty::F64 => format!("velox_jbuf_f64(&{buf_var}, ({val_expr})); "),
            Ty::Bool => format!("velox_jbuf_bool(&{buf_var}, ({val_expr})); "),
            Ty::Str => format!("velox_jbuf_str(&{buf_var}, ({val_expr})); "),
            Ty::List(elem) => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let h = format!("_jl_{id}");
                let n = format!("_jn_{id}");
                let i = format!("_ji_{id}");
                let suffix = list_suffix(elem);
                let elem_c = c_ty(elem);
                let ev = format!("_je_{id}");
                let inner = self.emit_json_encode_val(buf_var, elem, &ev);
                format!(
                    "{{ int64_t {h} = ({val_expr}); int64_t {n} = velox_list_{suffix}_len({h}); velox_jbuf_ch(&{buf_var}, '['); for (int64_t {i} = 0; {i} < {n}; {i}++) {{ if ({i} > 0) velox_jbuf_ch(&{buf_var}, ','); {elem_c} {ev} = velox_list_{suffix}_get({h}, {i}); {inner} }} velox_jbuf_ch(&{buf_var}, ']'); }} "
                )
            }
            Ty::Option(elem) => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let ov = format!("_jo_{id}");
                let inner = self.emit_json_encode_val(buf_var, elem, &format!("{ov}.value"));
                format!(
                    "{{ {} {ov} = ({val_expr}); if ({ov}.has_value) {{ {inner} }} else {{ velox_jbuf_raw(&{buf_var}, \"null\"); }} }} ",
                    c_ty(ty)
                )
            }
            Ty::Tuple(elems) => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let tv = format!("_jt_{id}");
                let mut code = format!(
                    "{{ {} {tv} = ({val_expr}); velox_jbuf_ch(&{buf_var}, '['); ",
                    c_ty(ty)
                );
                for (i, et) in elems.iter().enumerate() {
                    if i > 0 {
                        code.push_str(&format!("velox_jbuf_ch(&{buf_var}, ','); "));
                    }
                    code.push_str(&self.emit_json_encode_val(buf_var, et, &format!("{tv}.f{i}")));
                }
                code.push_str(&format!("velox_jbuf_ch(&{buf_var}, ']'); }} "));
                code
            }
            Ty::Struct(name) => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let sv = format!("_js_{id}");
                let fields: Vec<(String, Ty)> = self
                    .struct_fields
                    .get(name)
                    .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                    .unwrap_or_default();
                let mut code = format!(
                    "{{ {} {sv} = ({val_expr}); velox_jbuf_ch(&{buf_var}, '{{'); ",
                    c_ty(ty)
                );
                for (i, (fname, fty)) in fields.iter().enumerate() {
                    if i > 0 {
                        code.push_str(&format!("velox_jbuf_ch(&{buf_var}, ','); "));
                    }
                    let fesc = escape_c_string(fname);
                    code.push_str(&format!(
                        "velox_jbuf_str(&{buf_var}, \"{fesc}\"); velox_jbuf_ch(&{buf_var}, ':'); "
                    ));
                    code.push_str(&self.emit_json_encode_val(
                        buf_var,
                        fty,
                        &format!("{sv}.{}", c_field_name(fname)),
                    ));
                }
                code.push_str(&format!("velox_jbuf_ch(&{buf_var}, '}}'); }} "));
                code
            }
            _ => format!("velox_jbuf_raw(&{buf_var}, \"null\"); "),
        }
    }

    fn emit_json_decode_into(&mut self, ty: &Ty, ptr_var: &str, dst: &str) -> String {
        match ty {
            Ty::I64 => {
                format!("if (_dec_ok) {{ _dec_ok = velox_j_parse_i64(&{ptr_var}, &({dst})); }} ")
            }
            Ty::F64 => {
                format!("if (_dec_ok) {{ _dec_ok = velox_j_parse_f64(&{ptr_var}, &({dst})); }} ")
            }
            Ty::Bool => {
                format!("if (_dec_ok) {{ _dec_ok = velox_j_parse_bool(&{ptr_var}, &({dst})); }} ")
            }
            Ty::Str => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                format!(
                    "if (_dec_ok) {{ char *_jstr_{id} = NULL; _dec_ok = velox_j_parse_str(&{ptr_var}, &_jstr_{id}); if (_dec_ok) {dst} = _jstr_{id}; }} "
                )
            }
            Ty::List(elem) => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let suffix = list_suffix(elem);
                let elem_c = c_ty(elem);
                let lv = format!("_jdl_{id}");
                let ev = format!("_jde_{id}");
                let inner = self.emit_json_decode_into(elem, ptr_var, &ev);
                format!(
                    "if (_dec_ok) {{ int64_t {lv} = velox_list_{suffix}_new(); if (!velox_j_expect(&{ptr_var}, '[')) {{ _dec_ok = false; }} else {{ velox_j_ws(&{ptr_var}); if (*{ptr_var} == ']') {{ {ptr_var}++; }} else {{ for (;;) {{ {elem_c} {ev} = {{0}}; {inner} if (!_dec_ok) break; velox_list_{suffix}_push({lv}, {ev}); velox_j_ws(&{ptr_var}); if (*{ptr_var} == ',') {{ {ptr_var}++; continue; }} if (*{ptr_var} == ']') {{ {ptr_var}++; break; }} _dec_ok = false; break; }} }} }} if (_dec_ok) {dst} = {lv}; }} "
                )
            }
            Ty::Option(elem) => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let ev = format!("_jdo_{id}");
                let inner = self.emit_json_decode_into(elem, ptr_var, &ev);
                format!(
                    "if (_dec_ok) {{ velox_j_ws(&{ptr_var}); if (strncmp({ptr_var}, \"null\", 4) == 0) {{ {ptr_var} += 4; {dst}.has_value = false; }} else {{ {} {ev} = {{0}}; {inner} if (_dec_ok) {{ {dst}.has_value = true; {dst}.value = {ev}; }} }} }} ",
                    c_ty(elem)
                )
            }
            Ty::Tuple(elems) => {
                let mut code = format!(
                    "if (_dec_ok) {{ if (!velox_j_expect(&{ptr_var}, '[')) {{ _dec_ok = false; }} else {{ "
                );
                for (i, et) in elems.iter().enumerate() {
                    if i > 0 {
                        code.push_str(&format!(
                            "if (_dec_ok && !velox_j_expect(&{ptr_var}, ',')) _dec_ok = false; "
                        ));
                    }
                    code.push_str(&self.emit_json_decode_into(et, ptr_var, &format!("{dst}.f{i}")));
                }
                code.push_str(&format!(
                    "if (_dec_ok && !velox_j_expect(&{ptr_var}, ']')) _dec_ok = false; }} }} "
                ));
                code
            }
            Ty::Struct(name) => {
                let id = self.temp_counter;
                self.temp_counter += 1;
                let fields: Vec<(String, Ty)> = self
                    .struct_fields
                    .get(name)
                    .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                    .unwrap_or_default();
                let mut branches = String::new();
                for (fname, fty) in &fields {
                    let fesc = escape_c_string(fname);
                    let fdec = self.emit_json_decode_into(
                        fty,
                        ptr_var,
                        &format!("{dst}.{}", c_field_name(fname)),
                    );
                    branches.push_str(&format!(
                        "if (strcmp(_jk_{id}, \"{fesc}\") == 0) {{ {fdec} }} else "
                    ));
                }
                branches.push_str(&format!(
                    "{{ if (!velox_j_skip_val(&{ptr_var})) _dec_ok = false; }}"
                ));
                format!(
                    "if (_dec_ok) {{ if (!velox_j_expect(&{ptr_var}, '{{')) {{ _dec_ok = false; }} else {{ velox_j_ws(&{ptr_var}); if (*{ptr_var} == '}}') {{ {ptr_var}++; }} else {{ for (;;) {{ char *_jk_{id} = NULL; if (!velox_j_parse_str(&{ptr_var}, &_jk_{id})) {{ _dec_ok = false; break; }} if (!velox_j_expect(&{ptr_var}, ':')) {{ free(_jk_{id}); _dec_ok = false; break; }} {branches} free(_jk_{id}); if (!_dec_ok) break; velox_j_ws(&{ptr_var}); if (*{ptr_var} == ',') {{ {ptr_var}++; continue; }} if (*{ptr_var} == '}}') {{ {ptr_var}++; break; }} _dec_ok = false; break; }} }} }} }} "
                )
            }
            _ => "_dec_ok = false; ".to_string(),
        }
    }
}

fn mangle_c_name(prefix: &str, name: &str) -> String {
    let encoded: String = name
        .as_bytes()
        .iter()
        .map(|byte| format!("{:02x}", byte))
        .collect();
    format!("{}{}", prefix, encoded)
}

fn c_var_name(name: &str) -> String {
    mangle_c_name("vxv_", name)
}

fn c_struct_name(name: &str) -> String {
    mangle_c_name("vxt_", name)
}

fn c_enum_name(name: &str) -> String {
    mangle_c_name("vxe_", name)
}

fn c_field_name(name: &str) -> String {
    mangle_c_name("vxm_", name)
}

fn escape_c_string(s: &str) -> String {
    let mut out = String::new();

    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\000"),
            c if c.is_control() => {
                let mut buf = [0u8; 4];
                for byte in c.encode_utf8(&mut buf).as_bytes() {
                    out.push_str(&format!("\\{:03o}", byte));
                }
            }
            c => out.push(c),
        }
    }

    out
}

fn ty_mangle_tag(t: &Ty) -> String {
    match t {
        Ty::I64 => "i64".into(),
        Ty::Range => "range".into(),
        Ty::Option(inner) => format!("O_{}", ty_mangle_tag(inner)),
        Ty::Result(ok, err) => format!("R_{}_{}", ty_mangle_tag(ok), ty_mangle_tag(err)),
        Ty::Union(vs) => {
            let parts: Vec<String> = vs.iter().map(ty_mangle_tag).collect();
            format!("U{}_{}", vs.len(), parts.join("_"))
        }
        Ty::F64 => "f64".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "str".into(),
        Ty::Void => "void".into(),
        Ty::Any => "any".into(),
        Ty::List(inner) => format!("list_{}", ty_mangle_tag(inner)),
        Ty::Struct(name) | Ty::GenericStruct(name, _) | Ty::Enum(name) | Ty::TypeParam(name) => {
            let hex: String = name.bytes().map(|b| format!("{:02x}", b)).collect();
            format!("S{}", hex)
        }
        Ty::HashMap => "hashmap".into(),
        Ty::HashSet => "hashset".into(),
        Ty::Tuple(elems) => {
            let parts: Vec<String> = elems.iter().map(ty_mangle_tag).collect();
            format!("T{}_{}", elems.len(), parts.join("_"))
        }
        Ty::Ref(inner) => format!("ref_{}", ty_mangle_tag(inner)),
        Ty::MutRef(inner) => format!("mref_{}", ty_mangle_tag(inner)),
        Ty::Task(inner) => format!("task_{}", ty_mangle_tag(inner)),
    }
}

fn task_c_name(inner: &Ty) -> String {
    format!("velox_task_h_{}", ty_mangle_tag(inner))
}

fn tuple_c_name(elems: &[Ty]) -> String {
    let parts: Vec<String> = elems.iter().map(ty_mangle_tag).collect();
    format!("velox_tup_{}", parts.join("_"))
}

fn option_c_name(inner: &Ty) -> String {
    format!("velox_opt_{}", ty_mangle_tag(inner))
}

fn result_c_name(ok: &Ty, err: &Ty) -> String {
    format!("velox_res_{}_{}", ty_mangle_tag(ok), ty_mangle_tag(err))
}

fn union_c_name(variants: &[Ty]) -> String {
    let parts: Vec<String> = variants.iter().map(ty_mangle_tag).collect();
    format!("velox_uni_{}", parts.join("_"))
}

fn ty_deps_satisfied(ty: &Ty, structs: &HashSet<String>, composites: &HashSet<String>) -> bool {
    match ty {
        Ty::Struct(dep) => structs.contains(dep),
        Ty::Tuple(elems) => composites.contains(&tuple_c_name(elems)),
        Ty::Option(inner) => {
            if **inner == Ty::Void {
                true
            } else {
                composites.contains(&option_c_name(inner))
            }
        }
        Ty::Result(ok, err) => composites.contains(&result_c_name(ok, err)),
        Ty::Union(variants) => composites.contains(&union_c_name(variants)),
        Ty::Task(inner) => composites.contains(&task_c_name(inner)),
        _ => true,
    }
}

fn register_tuple_ty(ty: &Ty, seen: &mut HashSet<String>, out: &mut Vec<Ty>) {
    match ty {
        Ty::Tuple(elems) => {
            for elem in elems {
                register_tuple_ty(elem, seen, out);
            }
            let name = tuple_c_name(elems);
            if seen.insert(name) {
                out.push(ty.clone());
            }
        }
        Ty::Option(inner) if **inner != Ty::Void => {
            register_tuple_ty(inner, seen, out);
            let name = option_c_name(inner);
            if seen.insert(name) {
                out.push(ty.clone());
            }
        }
        Ty::Result(ok, err) => {
            register_tuple_ty(ok, seen, out);
            register_tuple_ty(err, seen, out);
            let name = result_c_name(ok, err);
            if seen.insert(name) {
                out.push(ty.clone());
            }
        }
        Ty::Union(variants) => {
            for v in variants {
                register_tuple_ty(v, seen, out);
            }
            let name = union_c_name(variants);
            if seen.insert(name) {
                out.push(ty.clone());
            }
        }
        Ty::Task(inner) => {
            if **inner != Ty::Void {
                register_tuple_ty(inner, seen, out);
            }
            let name = task_c_name(inner);
            if seen.insert(name) {
                out.push(ty.clone());
            }
        }
        Ty::Ref(inner) | Ty::MutRef(inner) | Ty::List(inner) => {
            register_tuple_ty(inner, seen, out);
        }
        _ => {}
    }
}

fn collect_expr_tuples(
    e: &Expr,
    var_ty: &HashMap<String, Ty>,
    struct_fields: &HashMap<String, HashMap<String, Ty>>,
    fn_ret: &HashMap<String, Ty>,
    seen: &mut HashSet<String>,
    out: &mut Vec<Ty>,
) -> Ty {
    match e {
        Expr::Located(inner, _) => {
            collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out)
        }
        Expr::Int(_) => Ty::I64,
        Expr::Float(_) => Ty::F64,
        Expr::Bool(_) => Ty::Bool,
        Expr::Null => Ty::Option(Box::new(Ty::Void)),
        Expr::Not(inner) => {
            collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out);
            Ty::Bool
        }
        Expr::Neg(inner) => collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out),
        Expr::Str(_) => Ty::Str,
        Expr::Spawn { body, expr } => {
            let mut inner_vars = var_ty.clone();
            collect_stmt_tuples(body, &mut inner_vars, struct_fields, fn_ret, seen, out);
            let mut ret_ty = None;
            infer_spawn_body_ret_ty(
                body,
                &mut var_ty.clone(),
                struct_fields,
                fn_ret,
                &mut ret_ty,
            );
            let final_ret = if let Some(ex) = expr {
                collect_expr_tuples(ex, &inner_vars, struct_fields, fn_ret, seen, out)
            } else {
                ret_ty.unwrap_or(Ty::Void)
            };
            let t = Ty::Task(Box::new(final_ret));
            register_tuple_ty(&t, seen, out);
            t
        }
        Expr::Join(inner) => {
            match collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out) {
                Ty::Task(t) => *t,
                other => other,
            }
        }
        Expr::Grad { var, at, body } => {
            collect_expr_tuples(at, var_ty, struct_fields, fn_ret, seen, out);
            let mut inner = var_ty.clone();
            inner.insert(var.clone(), Ty::F64);
            collect_stmt_tuples(body, &mut inner, struct_fields, fn_ret, seen, out);
            Ty::F64
        }
        Expr::ParMap { var, iter, body } => {
            let it = collect_expr_tuples(iter, var_ty, struct_fields, fn_ret, seen, out);
            let elem_in = match it {
                Ty::List(t) => *t,
                _ => Ty::I64,
            };
            let mut inner = var_ty.clone();
            inner.insert(var.clone(), elem_in);
            collect_stmt_tuples(body, &mut inner, struct_fields, fn_ret, seen, out);
            let mut ret_ty = None;
            infer_spawn_body_ret_ty(body, &mut inner, struct_fields, fn_ret, &mut ret_ty);
            let out_ty = Ty::List(Box::new(ret_ty.unwrap_or(Ty::I64)));
            register_tuple_ty(&out_ty, seen, out);
            out_ty
        }
        Expr::CaptureForeign {
            env_args,
            ret_ty,
            timeout_ms,
            ..
        } => {
            for (_, v) in env_args {
                collect_expr_tuples(v, var_ty, struct_fields, fn_ret, seen, out);
            }
            if let Some(t) = timeout_ms {
                collect_expr_tuples(t, var_ty, struct_fields, fn_ret, seen, out);
            }
            let ok_ty = ret_ty.clone().unwrap_or(Ty::Str);
            let r = Ty::Result(Box::new(ok_ty), Box::new(Ty::Str));
            register_tuple_ty(&r, seen, out);
            r
        }
        Expr::Ok(inner) => {
            let it = collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out);
            let r = Ty::Result(Box::new(it), Box::new(Ty::Void));
            register_tuple_ty(&r, seen, out);
            r
        }
        Expr::Err(inner) => {
            let it = collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out);
            let r = Ty::Result(Box::new(Ty::Void), Box::new(it));
            register_tuple_ty(&r, seen, out);
            r
        }
        Expr::Ref(inner) => Ty::Ref(Box::new(collect_expr_tuples(
            inner,
            var_ty,
            struct_fields,
            fn_ret,
            seen,
            out,
        ))),
        Expr::MutRef(inner) => Ty::MutRef(Box::new(collect_expr_tuples(
            inner,
            var_ty,
            struct_fields,
            fn_ret,
            seen,
            out,
        ))),
        Expr::Deref(inner) => {
            match collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out) {
                Ty::Ref(t) | Ty::MutRef(t) => *t,
                other => other,
            }
        }
        Expr::Cast(inner, target) => {
            collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out);
            target.clone()
        }
        Expr::Try(inner) => {
            match collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out) {
                Ty::Result(ok_t, _) => *ok_t,
                Ty::Option(t) => *t,
                other => other,
            }
        }
        Expr::Loop { body, .. } => {
            collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
            Ty::Void
        }
        Expr::EnumInit {
            enum_name, args, ..
        } => {
            for a in args {
                collect_expr_tuples(a, var_ty, struct_fields, fn_ret, seen, out);
            }
            Ty::Enum(enum_name.clone().unwrap_or_default())
        }
        Expr::GenericCall(n, _, args) => {
            for a in args {
                collect_expr_tuples(&a.value, var_ty, struct_fields, fn_ret, seen, out);
            }
            fn_ret.get(n).cloned().unwrap_or(Ty::Void)
        }
        Expr::GenericStructInit(n, _, fields) => {
            for (_, v) in fields {
                collect_expr_tuples(v, var_ty, struct_fields, fn_ret, seen, out);
            }
            Ty::Struct(n.clone())
        }
        Expr::Array(items) => {
            if items.is_empty() {
                return Ty::List(Box::new(Ty::I64));
            }
            let mut elem_ty: Option<Ty> = None;
            let mut mixed = false;
            for item in items {
                let t = collect_expr_tuples(item, var_ty, struct_fields, fn_ret, seen, out);
                if let Some(ref cur) = elem_ty {
                    if *cur != t {
                        mixed = true;
                    }
                } else {
                    elem_ty = Some(t);
                }
            }
            if mixed {
                Ty::List(Box::new(Ty::Any))
            } else {
                Ty::List(Box::new(elem_ty.unwrap_or(Ty::I64)))
            }
        }
        Expr::Spread(inner) => collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out),
        Expr::Tuple(items) => {
            let tys: Vec<Ty> = items
                .iter()
                .map(|item| collect_expr_tuples(item, var_ty, struct_fields, fn_ret, seen, out))
                .collect();
            let tup = Ty::Tuple(tys);
            register_tuple_ty(&tup, seen, out);
            tup
        }
        Expr::Index(base, idx) => {
            let bt = collect_expr_tuples(base, var_ty, struct_fields, fn_ret, seen, out);
            collect_expr_tuples(idx, var_ty, struct_fields, fn_ret, seen, out);
            match bt {
                Ty::List(inner) => *inner,
                _ => Ty::I64,
            }
        }
        Expr::Slice(base, start, end, _) => {
            let bt = collect_expr_tuples(base, var_ty, struct_fields, fn_ret, seen, out);
            collect_expr_tuples(start, var_ty, struct_fields, fn_ret, seen, out);
            collect_expr_tuples(end, var_ty, struct_fields, fn_ret, seen, out);
            match bt {
                Ty::List(inner) => Ty::List(inner),
                _ => Ty::Str,
            }
        }
        Expr::Range { start, end, .. } => {
            collect_expr_tuples(start, var_ty, struct_fields, fn_ret, seen, out);
            collect_expr_tuples(end, var_ty, struct_fields, fn_ret, seen, out);
            Ty::Range
        }
        Expr::Var(n) => var_ty.get(n).cloned().unwrap_or(Ty::I64),
        Expr::Bin(l, op, r) => {
            let lt = collect_expr_tuples(l, var_ty, struct_fields, fn_ret, seen, out);
            collect_expr_tuples(r, var_ty, struct_fields, fn_ret, seen, out);
            match op {
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Gt
                | BinOp::Le
                | BinOp::Ge
                | BinOp::And
                | BinOp::Or => Ty::Bool,
                _ => lt,
            }
        }
        Expr::Ternary(c, y, n) => {
            collect_expr_tuples(c, var_ty, struct_fields, fn_ret, seen, out);
            let yt = collect_expr_tuples(y, var_ty, struct_fields, fn_ret, seen, out);
            let nt = collect_expr_tuples(n, var_ty, struct_fields, fn_ret, seen, out);
            if matches!(yt, Ty::Option(ref i) if **i == Ty::Void)
                && !matches!(nt, Ty::Option(ref i) if **i == Ty::Void)
            {
                let res = if matches!(nt, Ty::Option(_)) {
                    nt
                } else {
                    Ty::Option(Box::new(nt))
                };
                register_tuple_ty(&res, seen, out);
                res
            } else if matches!(nt, Ty::Option(ref i) if **i == Ty::Void)
                && !matches!(yt, Ty::Option(ref i) if **i == Ty::Void)
            {
                let res = if matches!(yt, Ty::Option(_)) {
                    yt
                } else {
                    Ty::Option(Box::new(yt))
                };
                register_tuple_ty(&res, seen, out);
                res
            } else {
                yt
            }
        }
        Expr::Match(scrut, arms) => {
            collect_expr_tuples(scrut, var_ty, struct_fields, fn_ret, seen, out);
            let mut rt = Ty::I64;
            for arm in arms {
                if let Some(g) = &arm.guard {
                    collect_expr_tuples(g, var_ty, struct_fields, fn_ret, seen, out);
                }
                rt = collect_expr_tuples(&arm.value, var_ty, struct_fields, fn_ret, seen, out);
            }
            rt
        }
        Expr::Call(n, args) => {
            for arg in args {
                collect_expr_tuples(&arg.value, var_ty, struct_fields, fn_ret, seen, out);
            }
            if matches!(
                n.as_str(),
                "tensor_scale"
                    | "tensor_add"
                    | "tensor_sub"
                    | "tensor_mul"
                    | "tensor_relu"
                    | "tensor_sigmoid"
                    | "tensor_zeros"
                    | "tensor_softmax"
                    | "tensor_norm"
                    | "tensor_clip"
                    | "tensor_randn"
                    | "matmul"
            ) {
                return Ty::List(Box::new(Ty::F64));
            }
            if n == "tensor_argmax" {
                return Ty::I64;
            }
            if matches!(
                n.as_str(),
                "tensor_sum"
                    | "tensor_mean"
                    | "tensor_dot"
                    | "tensor_cosine_sim"
                    | "mse_loss"
                    | "cross_entropy"
                    | "sqrt"
                    | "pow"
                    | "sin"
                    | "cos"
                    | "tan"
                    | "floor"
                    | "ceil"
                    | "fabs"
                    | "rand_float"
            ) {
                return Ty::F64;
            }
            if matches!(
                n.as_str(),
                "fs_exists"
                    | "fs_remove"
                    | "fs_mkdir"
                    | "map_has"
                    | "map_remove"
                    | "set_insert"
                    | "set_contains"
                    | "set_remove"
                    | "write_file"
                    | "str_eq"
            ) {
                return Ty::Bool;
            }
            if matches!(
                n.as_str(),
                "json_stringify_kv" | "format" | "read_file" | "str_slice" | "str_concat"
            ) {
                return Ty::Str;
            }
            if matches!(n.as_str(), "fs_read" | "json_get_str") {
                let r = Ty::Result(Box::new(Ty::Str), Box::new(Ty::Str));
                register_tuple_ty(&r, seen, out);
                return r;
            }
            if matches!(n.as_str(), "fs_write" | "json_get_int" | "map_get") {
                let r = Ty::Result(Box::new(Ty::I64), Box::new(Ty::Str));
                register_tuple_ty(&r, seen, out);
                return r;
            }
            if n == "json_get_bool" {
                let r = Ty::Result(Box::new(Ty::Bool), Box::new(Ty::Str));
                register_tuple_ty(&r, seen, out);
                return r;
            }
            if n == "map_new" {
                return Ty::HashMap;
            }
            if n == "set_new" {
                return Ty::HashSet;
            }
            if n == "assert" || n == "panic" || n == "sleep_ms" || n == "rand_seed" {
                return Ty::Void;
            }
            fn_ret.get(n).cloned().unwrap_or(Ty::I64)
        }
        Expr::PythonCall { args, .. } => {
            for arg in args {
                collect_expr_tuples(arg, var_ty, struct_fields, fn_ret, seen, out);
            }
            Ty::F64
        }
        Expr::MethodCall(recv, method, args) => {
            collect_expr_tuples(recv, var_ty, struct_fields, fn_ret, seen, out);
            for arg in args {
                collect_expr_tuples(arg, var_ty, struct_fields, fn_ret, seen, out);
            }
            match method.as_str() {
                "contains" => Ty::Bool,
                "push" => Ty::Void,
                _ => Ty::I64,
            }
        }
        Expr::StructInit(n, fields) => {
            for (_, v) in fields {
                collect_expr_tuples(v, var_ty, struct_fields, fn_ret, seen, out);
            }
            Ty::Struct(n.clone())
        }
        Expr::Field(base, field) => {
            let bt = collect_expr_tuples(base, var_ty, struct_fields, fn_ret, seen, out);
            match bt {
                Ty::Struct(ref n) => struct_fields
                    .get(n)
                    .and_then(|m| m.get(field))
                    .cloned()
                    .unwrap_or(Ty::I64),
                _ => Ty::I64,
            }
        }
        Expr::OptField(base, field) => {
            let bt = collect_expr_tuples(base, var_ty, struct_fields, fn_ret, seen, out);
            let fty = match bt {
                Ty::Option(inner) => match *inner {
                    Ty::Struct(ref n) => struct_fields
                        .get(n)
                        .and_then(|m| m.get(field))
                        .cloned()
                        .unwrap_or(Ty::I64),
                    _ => Ty::I64,
                },
                _ => Ty::I64,
            };
            let res = if matches!(fty, Ty::Option(_)) {
                fty
            } else {
                Ty::Option(Box::new(fty))
            };
            register_tuple_ty(&res, seen, out);
            res
        }
        Expr::NullCoalesce(lhs, rhs) => {
            let lt = collect_expr_tuples(lhs, var_ty, struct_fields, fn_ret, seen, out);
            let rt = collect_expr_tuples(rhs, var_ty, struct_fields, fn_ret, seen, out);
            match lt {
                Ty::Option(inner) if *inner != Ty::Void => {
                    if rt == *inner {
                        *inner
                    } else {
                        Ty::Option(inner)
                    }
                }
                _ => rt,
            }
        }
    }
}

fn collect_stmt_tuples(
    stmts: &[Stmt],
    var_ty: &mut HashMap<String, Ty>,
    struct_fields: &HashMap<String, HashMap<String, Ty>>,
    fn_ret: &HashMap<String, Ty>,
    seen: &mut HashSet<String>,
    out: &mut Vec<Ty>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Let { name, ty, init, .. } => {
                let it = collect_expr_tuples(init, var_ty, struct_fields, fn_ret, seen, out);
                let t = ty.clone().unwrap_or(it);
                register_tuple_ty(&t, seen, out);
                var_ty.insert(name.clone(), t);
            }
            Stmt::LetTuple { bindings, ty, init } => {
                let it = collect_expr_tuples(init, var_ty, struct_fields, fn_ret, seen, out);
                let t = ty.clone().unwrap_or(it);
                register_tuple_ty(&t, seen, out);
                if let Ty::Tuple(elems) = t {
                    for ((name, _), et) in bindings.iter().zip(elems.iter()) {
                        var_ty.insert(name.clone(), et.clone());
                    }
                }
            }
            Stmt::Assign(_, e) | Stmt::Expr(e) => {
                collect_expr_tuples(e, var_ty, struct_fields, fn_ret, seen, out);
            }
            Stmt::FieldAssign(a, b) => {
                collect_expr_tuples(a, var_ty, struct_fields, fn_ret, seen, out);
                collect_expr_tuples(b, var_ty, struct_fields, fn_ret, seen, out);
            }
            Stmt::IndexAssign(a, b, c) => {
                collect_expr_tuples(a, var_ty, struct_fields, fn_ret, seen, out);
                collect_expr_tuples(b, var_ty, struct_fields, fn_ret, seen, out);
                collect_expr_tuples(c, var_ty, struct_fields, fn_ret, seen, out);
            }
            Stmt::Return(Some(e)) | Stmt::Break { value: Some(e), .. } => {
                let bt = collect_expr_tuples(e, var_ty, struct_fields, fn_ret, seen, out);
                register_tuple_ty(&bt, seen, out);
            }
            Stmt::If(c, t, e) => {
                collect_expr_tuples(c, var_ty, struct_fields, fn_ret, seen, out);
                collect_stmt_tuples(t, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
                collect_stmt_tuples(e, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
            }
            Stmt::While(c, b) => {
                collect_expr_tuples(c, var_ty, struct_fields, fn_ret, seen, out);
                collect_stmt_tuples(b, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
            }
            Stmt::For {
                var,
                start,
                end,
                body,
                ..
            }
            | Stmt::ParallelFor {
                var,
                start,
                end,
                body,
                ..
            } => {
                collect_expr_tuples(start, var_ty, struct_fields, fn_ret, seen, out);
                collect_expr_tuples(end, var_ty, struct_fields, fn_ret, seen, out);
                let mut inner = var_ty.clone();
                inner.insert(var.clone(), Ty::I64);
                collect_stmt_tuples(body, &mut inner, struct_fields, fn_ret, seen, out);
            }
            Stmt::ForEach { var, iter, body } => {
                collect_expr_tuples(iter, var_ty, struct_fields, fn_ret, seen, out);
                let mut inner = var_ty.clone();
                inner.insert(var.clone(), Ty::I64);
                collect_stmt_tuples(body, &mut inner, struct_fields, fn_ret, seen, out);
            }
            Stmt::Labeled(_, inner) => {
                collect_stmt_tuples(
                    std::slice::from_ref(inner),
                    var_ty,
                    struct_fields,
                    fn_ret,
                    seen,
                    out,
                );
            }
            Stmt::Defer(body) => {
                collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
            }
            Stmt::Guard { cond, else_body } => {
                collect_expr_tuples(cond, var_ty, struct_fields, fn_ret, seen, out);
                collect_stmt_tuples(
                    else_body,
                    &mut var_ty.clone(),
                    struct_fields,
                    fn_ret,
                    seen,
                    out,
                );
            }
            Stmt::LetStruct { init, .. } => {
                collect_expr_tuples(init, var_ty, struct_fields, fn_ret, seen, out);
            }
            Stmt::DerefAssign(a, b) => {
                collect_expr_tuples(a, var_ty, struct_fields, fn_ret, seen, out);
                collect_expr_tuples(b, var_ty, struct_fields, fn_ret, seen, out);
            }
            Stmt::Repeat { count: e, body } | Stmt::Bench { label: e, body } => {
                collect_expr_tuples(e, var_ty, struct_fields, fn_ret, seen, out);
                collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
            }
            Stmt::Trace(body) => {
                collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
            }
            Stmt::Batch {
                var,
                source,
                size,
                body,
            } => {
                collect_expr_tuples(source, var_ty, struct_fields, fn_ret, seen, out);
                collect_expr_tuples(size, var_ty, struct_fields, fn_ret, seen, out);
                let mut inner = var_ty.clone();
                inner.insert(var.clone(), Ty::List(Box::new(Ty::I64)));
                collect_stmt_tuples(body, &mut inner, struct_fields, fn_ret, seen, out);
            }
            Stmt::TensorDecl { name, values, .. } => {
                collect_expr_tuples(values, var_ty, struct_fields, fn_ret, seen, out);
                var_ty.insert(name.clone(), Ty::List(Box::new(Ty::F64)));
            }
            Stmt::MatrixDecl { name, rows, .. } => {
                for row in rows {
                    for cell in row {
                        collect_expr_tuples(cell, var_ty, struct_fields, fn_ret, seen, out);
                    }
                }
                var_ty.insert(name.clone(), Ty::List(Box::new(Ty::F64)));
            }
            Stmt::Sandbox(body) => {
                collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
            }
            Stmt::Require(c) | Stmt::Ensure(c) | Stmt::Invariant(c) => {
                collect_expr_tuples(c, var_ty, struct_fields, fn_ret, seen, out);
            }
            Stmt::With {
                name,
                init,
                cleanup,
                body,
                ..
            } => {
                let it = collect_expr_tuples(init, var_ty, struct_fields, fn_ret, seen, out);
                let mut inner = var_ty.clone();
                inner.insert(name.clone(), it);
                collect_stmt_tuples(
                    cleanup,
                    &mut inner.clone(),
                    struct_fields,
                    fn_ret,
                    seen,
                    out,
                );
                collect_stmt_tuples(body, &mut inner, struct_fields, fn_ret, seen, out);
            }
            Stmt::ForeignBlock { env_args, .. } => {
                for (_, v) in env_args {
                    collect_expr_tuples(v, var_ty, struct_fields, fn_ret, seen, out);
                }
            }
            Stmt::Lock { body, .. } | Stmt::Once(body) => {
                collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
            }
            Stmt::Checkpoint { every, body, .. } => {
                if let Some(ev) = every {
                    collect_expr_tuples(ev, var_ty, struct_fields, fn_ret, seen, out);
                }
                collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
            }
            Stmt::Budget {
                time_ms,
                mem_mb,
                body,
                else_body,
            } => {
                collect_expr_tuples(time_ms, var_ty, struct_fields, fn_ret, seen, out);
                if let Some(mm) = mem_mb {
                    collect_expr_tuples(mm, var_ty, struct_fields, fn_ret, seen, out);
                }
                collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
                collect_stmt_tuples(
                    else_body,
                    &mut var_ty.clone(),
                    struct_fields,
                    fn_ret,
                    seen,
                    out,
                );
            }
            Stmt::Timeout {
                ms,
                body,
                else_body,
            } => {
                collect_expr_tuples(ms, var_ty, struct_fields, fn_ret, seen, out);
                collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
                collect_stmt_tuples(
                    else_body,
                    &mut var_ty.clone(),
                    struct_fields,
                    fn_ret,
                    seen,
                    out,
                );
            }
            Stmt::Transaction { body, else_body } => {
                collect_stmt_tuples(body, &mut var_ty.clone(), struct_fields, fn_ret, seen, out);
                collect_stmt_tuples(
                    else_body,
                    &mut var_ty.clone(),
                    struct_fields,
                    fn_ret,
                    seen,
                    out,
                );
            }
            Stmt::Return(None)
            | Stmt::Break { value: None, .. }
            | Stmt::Continue { .. }
            | Stmt::Rollback => {}
        }
    }
}

fn collect_program_composites(
    p: &Program,
    struct_fields: &HashMap<String, HashMap<String, Ty>>,
    fn_ret: &HashMap<String, Ty>,
) -> Vec<Ty> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for en in &p.enums {
        for v in &en.variants {
            for ty in &v.fields {
                register_tuple_ty(ty, &mut seen, &mut out);
            }
        }
    }
    for st in &p.structs {
        for (_, ty) in &st.fields {
            register_tuple_ty(ty, &mut seen, &mut out);
        }
    }
    let mut static_vars = HashMap::new();
    for st in &p.statics {
        let inferred = collect_expr_tuples(
            &st.init,
            &static_vars,
            struct_fields,
            fn_ret,
            &mut seen,
            &mut out,
        );
        let ty = st.ty.clone().unwrap_or(inferred);
        register_tuple_ty(&ty, &mut seen, &mut out);
        static_vars.insert(st.name.clone(), ty);
    }
    for f in &p.fns {
        for (_, ty) in &f.params {
            register_tuple_ty(ty, &mut seen, &mut out);
        }
        register_tuple_ty(&f.ret, &mut seen, &mut out);
        let mut var_ty = static_vars.clone();
        for (n, ty) in &f.params {
            var_ty.insert(n.clone(), ty.clone());
        }
        for req in &f.requires {
            collect_expr_tuples(req, &var_ty, struct_fields, fn_ret, &mut seen, &mut out);
        }
        if !f.ensures.is_empty() {
            let mut ens_vars = var_ty.clone();
            if f.ret != Ty::Void {
                ens_vars.insert("result".into(), f.ret.clone());
            }
            for ens in &f.ensures {
                collect_expr_tuples(ens, &ens_vars, struct_fields, fn_ret, &mut seen, &mut out);
            }
        }
        for d in f.default_params.iter().flatten() {
            collect_expr_tuples(d, &var_ty, struct_fields, fn_ret, &mut seen, &mut out);
        }
        collect_stmt_tuples(
            &f.body,
            &mut var_ty,
            struct_fields,
            fn_ret,
            &mut seen,
            &mut out,
        );
    }
    for t in &p.tests {
        let mut var_ty = static_vars.clone();
        collect_stmt_tuples(
            &t.body,
            &mut var_ty,
            struct_fields,
            fn_ret,
            &mut seen,
            &mut out,
        );
    }
    out
}

fn list_suffix(elem_ty: &Ty) -> &'static str {
    match elem_ty {
        Ty::F64 => "f64",
        Ty::Bool => "bool",
        Ty::Str => "str",
        Ty::Any => "any",
        _ => "i64",
    }
}

fn c_ty(t: &Ty) -> String {
    match t {
        Ty::I64 | Ty::List(_) => "int64_t".into(),
        Ty::Range => "velox_range".into(),
        Ty::Option(inner) => option_c_name(inner),
        Ty::Result(ok, err) => result_c_name(ok, err),
        Ty::Union(variants) => union_c_name(variants),
        Ty::F64 => "double".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "velox_str".into(),
        Ty::Void => "void".into(),
        Ty::Any => "velox_any".into(),
        Ty::Struct(name) | Ty::GenericStruct(name, _) | Ty::TypeParam(name) => c_struct_name(name),
        Ty::HashMap => "velox_hashmap*".into(),
        Ty::HashSet => "velox_hashset*".into(),
        Ty::Enum(name) => c_enum_name(name),
        Ty::Tuple(elems) => tuple_c_name(elems),
        Ty::Ref(inner) => format!("const {}*", c_ty(inner)),
        Ty::MutRef(inner) => format!("{}*", c_ty(inner)),
        Ty::Task(inner) => format!("{}*", task_c_name(inner)),
    }
}

#[derive(Default)]
struct ParallelAccess {
    reads: HashMap<String, usize>,
    writes: HashMap<String, usize>,
    reduction_writes: HashMap<String, usize>,
    invalid_writes: HashSet<String>,
}

fn expr_root_var(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Located(inner, _) => expr_root_var(inner),
        Expr::Var(name) => Some(name),
        Expr::Field(base, _) | Expr::Index(base, _) => expr_root_var(base),
        _ => None,
    }
}

fn analyze_parallel_body(
    body: &[Stmt],
    loop_var: &str,
    outer_types: &HashMap<String, Ty>,
) -> Result<Vec<String>, String> {
    let outer: HashSet<String> = outer_types.keys().cloned().collect();
    let mut locals = HashSet::new();
    locals.insert(loop_var.to_string());

    let mut access = ParallelAccess::default();
    analyze_parallel_block(body, &outer, &mut locals, &mut access)?;

    let mut reductions = Vec::new();

    for (name, writes) in &access.writes {
        let valid_reduction = !access.invalid_writes.contains(name)
            && access.reduction_writes.get(name).copied().unwrap_or(0) == *writes
            && access.reads.get(name).copied().unwrap_or(0) == *writes;

        if !valid_reduction {
            return Err(format!(
                "E0601: parallel for writes to shared variable `{}`，but the update is not a supported reduction expression; currently supported forms are `{} = {} + expr` or `{} = expr + {}`",
                name, name, name, name, name
            ));
        }

        match outer_types.get(name) {
            Some(Ty::I64) | Some(Ty::F64) => {}
            Some(_) => {
                return Err(format!(
                    "E0602: parallel for reduction variable `{}` must have a numeric type",
                    name
                ));
            }
            None => {
                return Err(format!(
                    "E0603: cannot determine the type of parallel for variable `{}` ",
                    name
                ));
            }
        }

        reductions.push(name.clone());
    }

    reductions.sort();
    Ok(reductions)
}

fn analyze_parallel_block(
    stmts: &[Stmt],
    outer: &HashSet<String>,
    locals: &mut HashSet<String>,
    access: &mut ParallelAccess,
) -> Result<(), String> {
    for stmt in stmts {
        match stmt {
            Stmt::Let { name, init, .. } => {
                count_parallel_reads(init, outer, locals, access);
                locals.insert(name.clone());
            }
            Stmt::LetTuple { bindings, init, .. } => {
                count_parallel_reads(init, outer, locals, access);
                for (name, _) in bindings {
                    locals.insert(name.clone());
                }
            }

            Stmt::Assign(name, expr) => {
                if outer.contains(name) && !locals.contains(name) {
                    *access.writes.entry(name.clone()).or_insert(0) += 1;

                    if is_reduction_add(expr, name) {
                        *access.reduction_writes.entry(name.clone()).or_insert(0) += 1;
                    } else {
                        access.invalid_writes.insert(name.clone());
                    }
                }

                count_parallel_reads(expr, outer, locals, access);
            }

            Stmt::DerefAssign(target, value) => {
                if let Some(root) = expr_root_var(target) {
                    if outer.contains(root) && !locals.contains(root) {
                        return Err(format!(
                            "E0601: parallel for cannot modify shared reference `{}`",
                            root
                        ));
                    }
                }
                count_parallel_reads(target, outer, locals, access);
                count_parallel_reads(value, outer, locals, access);
            }

            Stmt::LetStruct { fields, init, .. } => {
                count_parallel_reads(init, outer, locals, access);
                for (_, bind_name, _) in fields {
                    locals.insert(bind_name.clone());
                }
            }

            Stmt::Defer(body) | Stmt::Trace(body) | Stmt::Lock { body, .. } | Stmt::Once(body) => {
                let mut nested_locals = locals.clone();
                analyze_parallel_block(body, outer, &mut nested_locals, access)?;
            }

            Stmt::Checkpoint { every, body, .. } => {
                if let Some(ev) = every {
                    count_parallel_reads(ev, outer, locals, access);
                }
                let mut b_locals = locals.clone();
                analyze_parallel_block(body, outer, &mut b_locals, access)?;
            }
            Stmt::Budget {
                time_ms,
                mem_mb,
                body,
                else_body,
            } => {
                count_parallel_reads(time_ms, outer, locals, access);
                if let Some(mm) = mem_mb {
                    count_parallel_reads(mm, outer, locals, access);
                }
                let mut b_locals = locals.clone();
                analyze_parallel_block(body, outer, &mut b_locals, access)?;
                let mut e_locals = locals.clone();
                analyze_parallel_block(else_body, outer, &mut e_locals, access)?;
            }
            Stmt::Timeout {
                ms,
                body,
                else_body,
            } => {
                count_parallel_reads(ms, outer, locals, access);
                let mut b_locals = locals.clone();
                analyze_parallel_block(body, outer, &mut b_locals, access)?;
                let mut e_locals = locals.clone();
                analyze_parallel_block(else_body, outer, &mut e_locals, access)?;
            }

            Stmt::Transaction { body, else_body } => {
                let mut b_locals = locals.clone();
                analyze_parallel_block(body, outer, &mut b_locals, access)?;
                let mut e_locals = locals.clone();
                analyze_parallel_block(else_body, outer, &mut e_locals, access)?;
            }

            Stmt::FieldAssign(target, value) => {
                if let Some(root) = expr_root_var(target) {
                    if outer.contains(root) && !locals.contains(root) {
                        return Err(format!(
                            "E0601: parallel for cannot modify shared struct field `{}`",
                            root
                        ));
                    }
                }
                count_parallel_reads(value, outer, locals, access);
            }

            Stmt::IndexAssign(base, index, value) => {
                if let Some(root) = expr_root_var(base) {
                    if outer.contains(root) && !locals.contains(root) {
                        return Err(format!(
                            "E0601: parallel for cannot modify shared array `{}`",
                            root
                        ));
                    }
                }
                count_parallel_reads(base, outer, locals, access);
                count_parallel_reads(index, outer, locals, access);
                count_parallel_reads(value, outer, locals, access);
            }
            Stmt::If(cond, then_body, else_body) => {
                count_parallel_reads(cond, outer, locals, access);

                let mut then_locals = locals.clone();
                analyze_parallel_block(then_body, outer, &mut then_locals, access)?;

                let mut else_locals = locals.clone();
                analyze_parallel_block(else_body, outer, &mut else_locals, access)?;
            }

            Stmt::While(cond, body) => {
                count_parallel_reads(cond, outer, locals, access);

                let mut nested_locals = locals.clone();
                analyze_parallel_block(body, outer, &mut nested_locals, access)?;
            }

            Stmt::Expr(expr) => {
                count_parallel_reads(expr, outer, locals, access);
            }

            Stmt::Return(_) => {
                return Err("E0604: return is not allowed inside parallel for".to_string());
            }

            Stmt::Break { .. } | Stmt::Continue { .. } => {
                return Err(
                    "E0606: break and continue are not allowed inside parallel for".to_string(),
                );
            }

            Stmt::For {
                var,
                start,
                end,
                body,
                ..
            } => {
                count_parallel_reads(start, outer, locals, access);
                count_parallel_reads(end, outer, locals, access);

                let mut nested_locals = locals.clone();
                nested_locals.insert(var.clone());
                analyze_parallel_block(body, outer, &mut nested_locals, access)?;
            }

            Stmt::ForEach { var, iter, body } => {
                count_parallel_reads(iter, outer, locals, access);
                let mut nested_locals = locals.clone();
                nested_locals.insert(var.clone());
                analyze_parallel_block(body, outer, &mut nested_locals, access)?;
            }

            Stmt::Guard {
                cond: e,
                else_body: body,
            }
            | Stmt::Repeat { count: e, body }
            | Stmt::Bench { label: e, body } => {
                count_parallel_reads(e, outer, locals, access);
                let mut nested_locals = locals.clone();
                analyze_parallel_block(body, outer, &mut nested_locals, access)?;
            }

            Stmt::Batch {
                var,
                source,
                size,
                body,
            } => {
                count_parallel_reads(source, outer, locals, access);
                count_parallel_reads(size, outer, locals, access);
                let mut nested_locals = locals.clone();
                nested_locals.insert(var.clone());
                analyze_parallel_block(body, outer, &mut nested_locals, access)?;
            }

            Stmt::TensorDecl { name, values, .. } => {
                count_parallel_reads(values, outer, locals, access);
                locals.insert(name.clone());
            }

            Stmt::Labeled(_, inner) => {
                analyze_parallel_block(std::slice::from_ref(inner), outer, locals, access)?;
            }

            Stmt::ParallelFor { .. } => {
                return Err(
                    "E0605: nested parallel for loops are not currently supported".to_string(),
                );
            }
            _ => {}
        }
    }

    Ok(())
}

fn count_parallel_reads(
    expr: &Expr,
    outer: &HashSet<String>,
    locals: &HashSet<String>,
    access: &mut ParallelAccess,
) {
    match expr {
        Expr::Located(inner, _) => count_parallel_reads(inner, outer, locals, access),
        Expr::Var(name) => {
            if outer.contains(name) && !locals.contains(name) {
                *access.reads.entry(name.clone()).or_insert(0) += 1;
            }
        }

        Expr::Not(inner) | Expr::Neg(inner) => count_parallel_reads(inner, outer, locals, access),

        Expr::Bin(left, _, right) => {
            count_parallel_reads(left, outer, locals, access);
            count_parallel_reads(right, outer, locals, access);
        }

        Expr::Ternary(cond, yes, no) => {
            count_parallel_reads(cond, outer, locals, access);
            count_parallel_reads(yes, outer, locals, access);
            count_parallel_reads(no, outer, locals, access);
        }
        Expr::Match(scrutinee, arms) => {
            count_parallel_reads(scrutinee, outer, locals, access);
            for arm in arms {
                if let Some(g) = &arm.guard {
                    count_parallel_reads(g, outer, locals, access);
                }
                count_parallel_reads(&arm.value, outer, locals, access);
            }
        }

        Expr::Call(_, args) => {
            for arg in args {
                count_parallel_reads(&arg.value, outer, locals, access);
            }
        }
        Expr::PythonCall { args, .. } => {
            for arg in args {
                count_parallel_reads(arg, outer, locals, access);
            }
        }
        Expr::MethodCall(receiver, _, args) => {
            count_parallel_reads(receiver, outer, locals, access);
            for arg in args {
                count_parallel_reads(arg, outer, locals, access);
            }
        }
        Expr::Field(base, _) | Expr::OptField(base, _) => {
            count_parallel_reads(base, outer, locals, access);
        }
        Expr::NullCoalesce(lhs, rhs) => {
            count_parallel_reads(lhs, outer, locals, access);
            count_parallel_reads(rhs, outer, locals, access);
        }
        Expr::Index(base, index) => {
            count_parallel_reads(base, outer, locals, access);
            count_parallel_reads(index, outer, locals, access);
        }
        Expr::Slice(base, start, end, _) => {
            count_parallel_reads(base, outer, locals, access);
            count_parallel_reads(start, outer, locals, access);
            count_parallel_reads(end, outer, locals, access);
        }
        Expr::Range { start, end, .. } => {
            count_parallel_reads(start, outer, locals, access);
            count_parallel_reads(end, outer, locals, access);
        }
        Expr::Array(items) | Expr::Tuple(items) => {
            for item in items {
                count_parallel_reads(item, outer, locals, access);
            }
        }
        Expr::Spread(inner) => count_parallel_reads(inner, outer, locals, access),
        Expr::StructInit(_, fields) => {
            for (_, e) in fields {
                count_parallel_reads(e, outer, locals, access);
            }
        }
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Null | Expr::Str(_) => {}
        _ => {}
    }
}

fn strip_located(mut expr: &Expr) -> &Expr {
    while let Expr::Located(inner, _) = expr {
        expr = inner;
    }
    expr
}

fn is_reduction_add(expr: &Expr, target: &str) -> bool {
    match strip_located(expr) {
        Expr::Bin(left, BinOp::Add, right) => {
            (matches!(strip_located(left), Expr::Var(name) if name == target)
                && count_var_occurrences(right, target) == 0)
                || (matches!(strip_located(right), Expr::Var(name) if name == target)
                    && count_var_occurrences(left, target) == 0)
        }
        _ => false,
    }
}

fn count_var_occurrences(expr: &Expr, target: &str) -> usize {
    match expr {
        Expr::Located(inner, _) => count_var_occurrences(inner, target),
        Expr::Not(inner) | Expr::Neg(inner) => count_var_occurrences(inner, target),

        Expr::Var(name) => usize::from(name == target),

        Expr::Bin(left, _, right) => {
            count_var_occurrences(left, target) + count_var_occurrences(right, target)
        }

        Expr::Ternary(cond, yes, no) => {
            count_var_occurrences(cond, target)
                + count_var_occurrences(yes, target)
                + count_var_occurrences(no, target)
        }
        Expr::Match(scrutinee, arms) => {
            count_var_occurrences(scrutinee, target)
                + arms
                    .iter()
                    .map(|arm| {
                        arm.guard
                            .as_ref()
                            .map(|g| count_var_occurrences(g, target))
                            .unwrap_or(0)
                            + count_var_occurrences(&arm.value, target)
                    })
                    .sum::<usize>()
        }

        Expr::Call(_, args) => args
            .iter()
            .map(|arg| count_var_occurrences(&arg.value, target))
            .sum(),
        Expr::PythonCall { args, .. } => args
            .iter()
            .map(|arg| count_var_occurrences(arg, target))
            .sum(),
        Expr::MethodCall(receiver, _, args) => {
            count_var_occurrences(receiver, target)
                + args
                    .iter()
                    .map(|arg| count_var_occurrences(arg, target))
                    .sum::<usize>()
        }
        Expr::Field(base, _) | Expr::OptField(base, _) => count_var_occurrences(base, target),
        Expr::NullCoalesce(lhs, rhs) => {
            count_var_occurrences(lhs, target) + count_var_occurrences(rhs, target)
        }
        Expr::Index(base, index) => {
            count_var_occurrences(base, target) + count_var_occurrences(index, target)
        }
        Expr::Slice(base, start, end, _) => {
            count_var_occurrences(base, target)
                + count_var_occurrences(start, target)
                + count_var_occurrences(end, target)
        }
        Expr::Range { start, end, .. } => {
            count_var_occurrences(start, target) + count_var_occurrences(end, target)
        }
        Expr::Array(items) | Expr::Tuple(items) => items
            .iter()
            .map(|item| count_var_occurrences(item, target))
            .sum(),
        Expr::Spread(inner) => count_var_occurrences(inner, target),
        Expr::StructInit(_, fields) => fields
            .iter()
            .map(|(_, e)| count_var_occurrences(e, target))
            .sum(),
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Null | Expr::Str(_) => 0,
        _ => 0,
    }
}

impl Default for CEmitter {
    fn default() -> Self {
        Self::new()
    }
}

fn infer_expr_ty_with(
    var_ty: &HashMap<String, Ty>,
    struct_fields: &HashMap<String, HashMap<String, Ty>>,
    fn_ret: &HashMap<String, Ty>,
    e: &Expr,
) -> Ty {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    collect_expr_tuples(e, var_ty, struct_fields, fn_ret, &mut seen, &mut out)
}

fn infer_spawn_body_ret_ty(
    stmts: &[Stmt],
    var_ty: &mut HashMap<String, Ty>,
    struct_fields: &HashMap<String, HashMap<String, Ty>>,
    fn_ret: &HashMap<String, Ty>,
    found: &mut Option<Ty>,
) {
    for s in stmts {
        match s {
            Stmt::Let { name, ty, init, .. } => {
                let t = ty
                    .clone()
                    .unwrap_or_else(|| infer_expr_ty_with(var_ty, struct_fields, fn_ret, init));
                var_ty.insert(name.clone(), t);
            }
            Stmt::LetTuple { bindings, ty, init } => {
                let t = ty
                    .clone()
                    .unwrap_or_else(|| infer_expr_ty_with(var_ty, struct_fields, fn_ret, init));
                if let Ty::Tuple(elems) = t {
                    for ((n, _), et) in bindings.iter().zip(elems.iter()) {
                        var_ty.insert(n.clone(), et.clone());
                    }
                }
            }
            Stmt::LetStruct {
                struct_name,
                fields,
                ..
            } => {
                for (fname, bind_name, _) in fields {
                    let fty = struct_fields
                        .get(struct_name)
                        .and_then(|m| m.get(fname))
                        .cloned()
                        .unwrap_or(Ty::I64);
                    var_ty.insert(bind_name.clone(), fty);
                }
            }
            Stmt::TensorDecl { name, .. } | Stmt::MatrixDecl { name, .. } => {
                var_ty.insert(name.clone(), Ty::List(Box::new(Ty::F64)));
            }
            Stmt::Sandbox(b) => {
                infer_spawn_body_ret_ty(b, &mut var_ty.clone(), struct_fields, fn_ret, found);
            }
            Stmt::With {
                name, init, body, ..
            } => {
                let it = infer_expr_ty_with(var_ty, struct_fields, fn_ret, init);
                let mut inner = var_ty.clone();
                inner.insert(name.clone(), it);
                infer_spawn_body_ret_ty(body, &mut inner, struct_fields, fn_ret, found);
            }
            Stmt::Return(Some(e)) => {
                if found.is_none() {
                    *found = Some(infer_expr_ty_with(var_ty, struct_fields, fn_ret, e));
                }
            }
            Stmt::If(_, t, e) => {
                infer_spawn_body_ret_ty(t, &mut var_ty.clone(), struct_fields, fn_ret, found);
                infer_spawn_body_ret_ty(e, &mut var_ty.clone(), struct_fields, fn_ret, found);
            }
            Stmt::While(_, b)
            | Stmt::Guard { else_body: b, .. }
            | Stmt::Repeat { body: b, .. }
            | Stmt::Bench { body: b, .. }
            | Stmt::Trace(b)
            | Stmt::Lock { body: b, .. }
            | Stmt::Once(b) => {
                infer_spawn_body_ret_ty(b, &mut var_ty.clone(), struct_fields, fn_ret, found);
            }
            Stmt::Checkpoint { body, .. } => {
                infer_spawn_body_ret_ty(body, &mut var_ty.clone(), struct_fields, fn_ret, found);
            }
            Stmt::Budget {
                body, else_body, ..
            }
            | Stmt::Timeout {
                body, else_body, ..
            }
            | Stmt::Transaction { body, else_body } => {
                infer_spawn_body_ret_ty(body, &mut var_ty.clone(), struct_fields, fn_ret, found);
                infer_spawn_body_ret_ty(
                    else_body,
                    &mut var_ty.clone(),
                    struct_fields,
                    fn_ret,
                    found,
                );
            }
            Stmt::For { var, body, .. } | Stmt::ParallelFor { var, body, .. } => {
                let mut inner = var_ty.clone();
                inner.insert(var.clone(), Ty::I64);
                infer_spawn_body_ret_ty(body, &mut inner, struct_fields, fn_ret, found);
            }
            Stmt::ForEach { var, iter, body } => {
                let iter_ty = infer_expr_ty_with(var_ty, struct_fields, fn_ret, iter);
                let elem_ty = match iter_ty {
                    Ty::List(inner) => *inner,
                    _ => Ty::I64,
                };
                let mut inner = var_ty.clone();
                inner.insert(var.clone(), elem_ty);
                infer_spawn_body_ret_ty(body, &mut inner, struct_fields, fn_ret, found);
            }
            Stmt::Batch {
                var, source, body, ..
            } => {
                let src_ty = infer_expr_ty_with(var_ty, struct_fields, fn_ret, source);
                let mut inner = var_ty.clone();
                inner.insert(var.clone(), src_ty);
                infer_spawn_body_ret_ty(body, &mut inner, struct_fields, fn_ret, found);
            }
            Stmt::Labeled(_, inner) => {
                infer_spawn_body_ret_ty(
                    std::slice::from_ref(inner),
                    &mut var_ty.clone(),
                    struct_fields,
                    fn_ret,
                    found,
                );
            }
            _ => {}
        }
    }
}

fn collect_free_vars_stmts(stmts: &[Stmt], bound: &mut HashSet<String>, out: &mut HashSet<String>) {
    for s in stmts {
        match s {
            Stmt::Let { name, init, .. } => {
                collect_free_vars_expr(init, bound, out);
                bound.insert(name.clone());
            }
            Stmt::LetTuple { bindings, init, .. } => {
                collect_free_vars_expr(init, bound, out);
                for (n, _) in bindings {
                    bound.insert(n.clone());
                }
            }
            Stmt::LetStruct { fields, init, .. } => {
                collect_free_vars_expr(init, bound, out);
                for (_, n, _) in fields {
                    bound.insert(n.clone());
                }
            }
            Stmt::Assign(name, val) => {
                if !bound.contains(name) {
                    out.insert(name.clone());
                }
                collect_free_vars_expr(val, bound, out);
            }
            Stmt::FieldAssign(target, value) => {
                collect_free_vars_expr(target, bound, out);
                collect_free_vars_expr(value, bound, out);
            }
            Stmt::IndexAssign(target, index, value) => {
                collect_free_vars_expr(target, bound, out);
                collect_free_vars_expr(index, bound, out);
                collect_free_vars_expr(value, bound, out);
            }
            Stmt::DerefAssign(a, b) => {
                collect_free_vars_expr(a, bound, out);
                collect_free_vars_expr(b, bound, out);
            }
            Stmt::Return(Some(e)) | Stmt::Expr(e) => {
                collect_free_vars_expr(e, bound, out);
            }
            Stmt::Break { value: Some(e), .. } => {
                collect_free_vars_expr(e, bound, out);
            }
            Stmt::If(c, t, e) => {
                collect_free_vars_expr(c, bound, out);
                collect_free_vars_stmts(t, &mut bound.clone(), out);
                collect_free_vars_stmts(e, &mut bound.clone(), out);
            }
            Stmt::While(c, b)
            | Stmt::Guard {
                cond: c,
                else_body: b,
            }
            | Stmt::Repeat { count: c, body: b }
            | Stmt::Bench { label: c, body: b } => {
                collect_free_vars_expr(c, bound, out);
                collect_free_vars_stmts(b, &mut bound.clone(), out);
            }
            Stmt::For {
                var,
                start,
                end,
                body,
                ..
            }
            | Stmt::ParallelFor {
                var,
                start,
                end,
                body,
                ..
            } => {
                collect_free_vars_expr(start, bound, out);
                collect_free_vars_expr(end, bound, out);
                let mut inner = bound.clone();
                inner.insert(var.clone());
                collect_free_vars_stmts(body, &mut inner, out);
            }
            Stmt::ForEach { var, iter, body } => {
                collect_free_vars_expr(iter, bound, out);
                let mut inner = bound.clone();
                inner.insert(var.clone());
                collect_free_vars_stmts(body, &mut inner, out);
            }
            Stmt::Batch {
                var,
                source,
                size,
                body,
            } => {
                collect_free_vars_expr(source, bound, out);
                collect_free_vars_expr(size, bound, out);
                let mut inner = bound.clone();
                inner.insert(var.clone());
                collect_free_vars_stmts(body, &mut inner, out);
            }
            Stmt::TensorDecl { name, values, .. } => {
                collect_free_vars_expr(values, bound, out);
                bound.insert(name.clone());
            }
            Stmt::MatrixDecl { name, rows, .. } => {
                for row in rows {
                    for cell in row {
                        collect_free_vars_expr(cell, bound, out);
                    }
                }
                bound.insert(name.clone());
            }
            Stmt::Sandbox(b) => {
                collect_free_vars_stmts(b, &mut bound.clone(), out);
            }
            Stmt::Require(c) | Stmt::Ensure(c) | Stmt::Invariant(c) => {
                collect_free_vars_expr(c, bound, out);
            }
            Stmt::With {
                name,
                init,
                cleanup,
                body,
                ..
            } => {
                collect_free_vars_expr(init, bound, out);
                let mut inner = bound.clone();
                inner.insert(name.clone());
                collect_free_vars_stmts(cleanup, &mut inner.clone(), out);
                collect_free_vars_stmts(body, &mut inner, out);
            }
            Stmt::ForeignBlock { env_args, .. } => {
                for (_, v) in env_args {
                    collect_free_vars_expr(v, bound, out);
                }
            }
            Stmt::Defer(b) | Stmt::Trace(b) | Stmt::Lock { body: b, .. } | Stmt::Once(b) => {
                collect_free_vars_stmts(b, &mut bound.clone(), out);
            }
            Stmt::Checkpoint { every, body, .. } => {
                if let Some(ev) = every {
                    collect_free_vars_expr(ev, bound, out);
                }
                collect_free_vars_stmts(body, &mut bound.clone(), out);
            }
            Stmt::Budget {
                time_ms,
                mem_mb,
                body,
                else_body,
            } => {
                collect_free_vars_expr(time_ms, bound, out);
                if let Some(mm) = mem_mb {
                    collect_free_vars_expr(mm, bound, out);
                }
                collect_free_vars_stmts(body, &mut bound.clone(), out);
                collect_free_vars_stmts(else_body, &mut bound.clone(), out);
            }
            Stmt::Timeout {
                ms,
                body,
                else_body,
            } => {
                collect_free_vars_expr(ms, bound, out);
                collect_free_vars_stmts(body, &mut bound.clone(), out);
                collect_free_vars_stmts(else_body, &mut bound.clone(), out);
            }
            Stmt::Transaction { body, else_body } => {
                collect_free_vars_stmts(body, &mut bound.clone(), out);
                collect_free_vars_stmts(else_body, &mut bound.clone(), out);
            }
            Stmt::Labeled(_, inner) => {
                collect_free_vars_stmts(std::slice::from_ref(inner), &mut bound.clone(), out);
            }
            Stmt::Return(None)
            | Stmt::Break { value: None, .. }
            | Stmt::Continue { .. }
            | Stmt::Rollback => {}
        }
    }
}

fn collect_free_vars_expr(e: &Expr, bound: &HashSet<String>, out: &mut HashSet<String>) {
    match e {
        Expr::Located(inner, _)
        | Expr::Not(inner)
        | Expr::Neg(inner)
        | Expr::Ok(inner)
        | Expr::Err(inner)
        | Expr::Ref(inner)
        | Expr::MutRef(inner)
        | Expr::Deref(inner)
        | Expr::Try(inner)
        | Expr::Cast(inner, _)
        | Expr::Spread(inner)
        | Expr::Field(inner, _)
        | Expr::OptField(inner, _)
        | Expr::Join(inner) => collect_free_vars_expr(inner, bound, out),
        Expr::Var(name) => {
            if !bound.contains(name) {
                out.insert(name.clone());
            }
        }
        Expr::Bin(a, _, b)
        | Expr::Index(a, b)
        | Expr::NullCoalesce(a, b)
        | Expr::Range {
            start: a, end: b, ..
        } => {
            collect_free_vars_expr(a, bound, out);
            collect_free_vars_expr(b, bound, out);
        }
        Expr::Ternary(c, y, n) => {
            collect_free_vars_expr(c, bound, out);
            collect_free_vars_expr(y, bound, out);
            collect_free_vars_expr(n, bound, out);
        }
        Expr::Call(_, args) | Expr::GenericCall(_, _, args) => {
            for a in args {
                collect_free_vars_expr(&a.value, bound, out);
            }
        }
        Expr::PythonCall { args, .. } | Expr::Array(args) | Expr::Tuple(args) => {
            for a in args {
                collect_free_vars_expr(a, bound, out);
            }
        }
        Expr::MethodCall(recv, _, args) => {
            collect_free_vars_expr(recv, bound, out);
            for a in args {
                collect_free_vars_expr(a, bound, out);
            }
        }
        Expr::StructInit(_, fields) | Expr::GenericStructInit(_, _, fields) => {
            for (_, v) in fields {
                collect_free_vars_expr(v, bound, out);
            }
        }
        Expr::EnumInit { args, .. } => {
            for a in args {
                collect_free_vars_expr(a, bound, out);
            }
        }
        Expr::Match(scrut, arms) => {
            collect_free_vars_expr(scrut, bound, out);
            for arm in arms {
                let mut inner = bound.clone();
                match &arm.pattern {
                    MatchPattern::Bind(n) | MatchPattern::Ok(n) | MatchPattern::Err(n) => {
                        inner.insert(n.clone());
                    }
                    MatchPattern::Variant { bindings, .. } => {
                        for b in bindings {
                            inner.insert(b.clone());
                        }
                    }
                    MatchPattern::Struct { fields, .. } => {
                        for (_, b) in fields {
                            inner.insert(b.clone());
                        }
                    }
                    _ => {}
                }
                if let Some(g) = &arm.guard {
                    collect_free_vars_expr(g, &inner, out);
                }
                collect_free_vars_expr(&arm.value, &inner, out);
            }
        }
        Expr::Loop { body, .. } => {
            collect_free_vars_stmts(body, &mut bound.clone(), out);
        }
        Expr::Spawn { body, expr } => {
            let mut inner = bound.clone();
            collect_free_vars_stmts(body, &mut inner, out);
            if let Some(ex) = expr {
                collect_free_vars_expr(ex, &inner, out);
            }
        }
        Expr::Slice(a, b, c, _) => {
            collect_free_vars_expr(a, bound, out);
            collect_free_vars_expr(b, bound, out);
            collect_free_vars_expr(c, bound, out);
        }
        Expr::Grad { var, at, body } => {
            collect_free_vars_expr(at, bound, out);
            let mut inner = bound.clone();
            inner.insert(var.clone());
            collect_free_vars_stmts(body, &mut inner, out);
        }
        Expr::ParMap { var, iter, body } => {
            collect_free_vars_expr(iter, bound, out);
            let mut inner = bound.clone();
            inner.insert(var.clone());
            collect_free_vars_stmts(body, &mut inner, out);
        }
        Expr::CaptureForeign { env_args, .. } => {
            for (_, v) in env_args {
                collect_free_vars_expr(v, bound, out);
            }
        }
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) | Expr::Null => {}
    }
}

fn collect_assigned_outer_vars(
    stmts: &[Stmt],
    bound: &mut HashSet<String>,
    out: &mut HashSet<String>,
) {
    for s in stmts {
        match s {
            Stmt::Let { name, .. } => {
                bound.insert(name.clone());
            }
            Stmt::LetTuple { bindings, .. } => {
                for (n, _) in bindings {
                    bound.insert(n.clone());
                }
            }
            Stmt::LetStruct { fields, .. } => {
                for (_, n, _) in fields {
                    bound.insert(n.clone());
                }
            }
            Stmt::TensorDecl { name, .. } | Stmt::MatrixDecl { name, .. } => {
                bound.insert(name.clone());
            }
            Stmt::Sandbox(b) => {
                collect_assigned_outer_vars(b, &mut bound.clone(), out);
            }
            Stmt::With {
                name,
                cleanup,
                body,
                ..
            } => {
                let mut inner = bound.clone();
                inner.insert(name.clone());
                collect_assigned_outer_vars(cleanup, &mut inner.clone(), out);
                collect_assigned_outer_vars(body, &mut inner, out);
            }
            Stmt::Assign(name, _) => {
                if !bound.contains(name) {
                    out.insert(name.clone());
                }
            }
            Stmt::FieldAssign(target, _) | Stmt::DerefAssign(target, _) => {
                if let Some(root) = expr_root_var(target) {
                    if !bound.contains(root) {
                        out.insert(root.to_string());
                    }
                }
            }
            Stmt::IndexAssign(target, _, _) => {
                if let Some(root) = expr_root_var(target) {
                    if !bound.contains(root) {
                        out.insert(root.to_string());
                    }
                }
            }
            Stmt::If(_, t, e) => {
                collect_assigned_outer_vars(t, &mut bound.clone(), out);
                collect_assigned_outer_vars(e, &mut bound.clone(), out);
            }
            Stmt::While(_, b)
            | Stmt::Guard { else_body: b, .. }
            | Stmt::Repeat { body: b, .. }
            | Stmt::Bench { body: b, .. }
            | Stmt::Defer(b)
            | Stmt::Trace(b)
            | Stmt::Lock { body: b, .. }
            | Stmt::Once(b) => {
                collect_assigned_outer_vars(b, &mut bound.clone(), out);
            }
            Stmt::Checkpoint { body, .. } => {
                collect_assigned_outer_vars(body, &mut bound.clone(), out);
            }
            Stmt::Budget {
                body, else_body, ..
            }
            | Stmt::Timeout {
                body, else_body, ..
            }
            | Stmt::Transaction { body, else_body } => {
                collect_assigned_outer_vars(body, &mut bound.clone(), out);
                collect_assigned_outer_vars(else_body, &mut bound.clone(), out);
            }
            Stmt::For { var, body, .. }
            | Stmt::ParallelFor { var, body, .. }
            | Stmt::ForEach { var, body, .. }
            | Stmt::Batch { var, body, .. } => {
                let mut inner = bound.clone();
                inner.insert(var.clone());
                collect_assigned_outer_vars(body, &mut inner, out);
            }
            Stmt::Labeled(_, inner) => {
                collect_assigned_outer_vars(std::slice::from_ref(inner), &mut bound.clone(), out);
            }
            _ => {}
        }
    }
}

fn is_valid_c_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn stmt_calls_non_omp_safe(stmts: &[Stmt]) -> bool {
    for s in stmts {
        match s {
            Stmt::ForeignBlock {
                env_args,
                timeout_ms,
                ..
            } => {
                if env_args.iter().any(|(_, e)| expr_calls_non_omp_safe(e))
                    || timeout_ms
                        .as_ref()
                        .is_some_and(|e| expr_calls_non_omp_safe(e))
                {
                    return true;
                }
            }
            Stmt::Let { init: e, .. }
            | Stmt::LetTuple { init: e, .. }
            | Stmt::LetStruct { init: e, .. }
            | Stmt::Assign(_, e)
            | Stmt::Expr(e)
            | Stmt::Return(Some(e))
            | Stmt::Break { value: Some(e), .. }
            | Stmt::Require(e)
            | Stmt::Ensure(e)
            | Stmt::Invariant(e)
            | Stmt::TensorDecl { values: e, .. } => {
                if expr_calls_non_omp_safe(e) {
                    return true;
                }
            }
            Stmt::MatrixDecl { rows, .. } => {
                if rows.iter().flatten().any(expr_calls_non_omp_safe) {
                    return true;
                }
            }
            Stmt::FieldAssign(a, b) | Stmt::DerefAssign(a, b) => {
                if expr_calls_non_omp_safe(a) || expr_calls_non_omp_safe(b) {
                    return true;
                }
            }
            Stmt::IndexAssign(a, b, c) => {
                if expr_calls_non_omp_safe(a)
                    || expr_calls_non_omp_safe(b)
                    || expr_calls_non_omp_safe(c)
                {
                    return true;
                }
            }
            Stmt::If(c, t, e) => {
                if expr_calls_non_omp_safe(c)
                    || stmt_calls_non_omp_safe(t)
                    || stmt_calls_non_omp_safe(e)
                {
                    return true;
                }
            }
            Stmt::While(c, b)
            | Stmt::Guard {
                cond: c,
                else_body: b,
            }
            | Stmt::Repeat { count: c, body: b }
            | Stmt::Bench { label: c, body: b } => {
                if expr_calls_non_omp_safe(c) || stmt_calls_non_omp_safe(b) {
                    return true;
                }
            }
            Stmt::For {
                start, end, body, ..
            }
            | Stmt::ParallelFor {
                start, end, body, ..
            } => {
                if expr_calls_non_omp_safe(start)
                    || expr_calls_non_omp_safe(end)
                    || stmt_calls_non_omp_safe(body)
                {
                    return true;
                }
            }
            Stmt::ForEach { iter, body, .. } => {
                if expr_calls_non_omp_safe(iter) || stmt_calls_non_omp_safe(body) {
                    return true;
                }
            }
            Stmt::Batch {
                source, size, body, ..
            } => {
                if expr_calls_non_omp_safe(source)
                    || expr_calls_non_omp_safe(size)
                    || stmt_calls_non_omp_safe(body)
                {
                    return true;
                }
            }
            Stmt::With {
                init,
                cleanup,
                body,
                ..
            } => {
                if expr_calls_non_omp_safe(init)
                    || stmt_calls_non_omp_safe(cleanup)
                    || stmt_calls_non_omp_safe(body)
                {
                    return true;
                }
            }
            Stmt::Sandbox(b)
            | Stmt::Defer(b)
            | Stmt::Trace(b)
            | Stmt::Lock { body: b, .. }
            | Stmt::Once(b) => {
                if stmt_calls_non_omp_safe(b) {
                    return true;
                }
            }
            Stmt::Checkpoint { every, body, .. } => {
                if every.as_ref().is_some_and(expr_calls_non_omp_safe)
                    || stmt_calls_non_omp_safe(body)
                {
                    return true;
                }
            }
            Stmt::Budget {
                time_ms,
                mem_mb,
                body,
                else_body,
            } => {
                if expr_calls_non_omp_safe(time_ms)
                    || mem_mb.as_ref().is_some_and(expr_calls_non_omp_safe)
                    || stmt_calls_non_omp_safe(body)
                    || stmt_calls_non_omp_safe(else_body)
                {
                    return true;
                }
            }
            Stmt::Timeout {
                ms,
                body,
                else_body,
            } => {
                if expr_calls_non_omp_safe(ms)
                    || stmt_calls_non_omp_safe(body)
                    || stmt_calls_non_omp_safe(else_body)
                {
                    return true;
                }
            }
            Stmt::Transaction { body, else_body } => {
                if stmt_calls_non_omp_safe(body) || stmt_calls_non_omp_safe(else_body) {
                    return true;
                }
            }
            Stmt::Labeled(_, inner) => {
                if stmt_calls_non_omp_safe(std::slice::from_ref(inner)) {
                    return true;
                }
            }
            Stmt::Return(None)
            | Stmt::Break { value: None, .. }
            | Stmt::Continue { .. }
            | Stmt::Rollback => {}
        }
    }
    false
}

fn expr_calls_non_omp_safe(e: &Expr) -> bool {
    match e {
        Expr::Located(inner, _) => expr_calls_non_omp_safe(inner),
        Expr::PythonCall { .. } => true,
        Expr::CaptureForeign {
            env_args,
            timeout_ms,
            ..
        } => {
            env_args.iter().any(|(_, e)| expr_calls_non_omp_safe(e))
                || timeout_ms
                    .as_ref()
                    .is_some_and(|e| expr_calls_non_omp_safe(e))
        }
        Expr::Call(n, args) => {
            if matches!(
                n.as_str(),
                "rand_int"
                    | "rand_float"
                    | "rand_seed"
                    | "tensor_randn"
                    | "print"
                    | "println"
                    | "write"
                    | "fs_write"
                    | "fs_remove"
                    | "fs_mkdir"
                    | "write_file"
                    | "map_set"
                    | "map_remove"
                    | "set_insert"
                    | "set_remove"
            ) {
                return true;
            }
            args.iter().any(|a| expr_calls_non_omp_safe(&a.value))
        }
        Expr::MethodCall(recv, method, args) => {
            if matches!(
                method.as_str(),
                "push" | "pop" | "remove" | "clear" | "sort" | "reverse" | "insert"
            ) {
                return true;
            }
            expr_calls_non_omp_safe(recv) || args.iter().any(expr_calls_non_omp_safe)
        }
        Expr::Not(x)
        | Expr::Neg(x)
        | Expr::Ok(x)
        | Expr::Err(x)
        | Expr::Ref(x)
        | Expr::MutRef(x)
        | Expr::Deref(x)
        | Expr::Try(x)
        | Expr::Cast(x, _)
        | Expr::Spread(x)
        | Expr::Field(x, _)
        | Expr::OptField(x, _)
        | Expr::Join(x) => expr_calls_non_omp_safe(x),
        Expr::Bin(a, _, b)
        | Expr::Index(a, b)
        | Expr::NullCoalesce(a, b)
        | Expr::Range {
            start: a, end: b, ..
        } => expr_calls_non_omp_safe(a) || expr_calls_non_omp_safe(b),
        Expr::Ternary(a, b, c) | Expr::Slice(a, b, c, _) => {
            expr_calls_non_omp_safe(a) || expr_calls_non_omp_safe(b) || expr_calls_non_omp_safe(c)
        }
        Expr::GenericCall(_, _, args) => args.iter().any(|a| expr_calls_non_omp_safe(&a.value)),
        Expr::Array(xs) | Expr::Tuple(xs) | Expr::EnumInit { args: xs, .. } => {
            xs.iter().any(expr_calls_non_omp_safe)
        }
        Expr::StructInit(_, fs) | Expr::GenericStructInit(_, _, fs) => {
            fs.iter().any(|(_, v)| expr_calls_non_omp_safe(v))
        }
        Expr::Match(scrut, arms) => {
            expr_calls_non_omp_safe(scrut)
                || arms.iter().any(|a| {
                    a.guard.as_ref().is_some_and(expr_calls_non_omp_safe)
                        || expr_calls_non_omp_safe(&a.value)
                })
        }
        Expr::Loop { body, .. } => stmt_calls_non_omp_safe(body),
        Expr::Spawn { body, expr } => {
            stmt_calls_non_omp_safe(body)
                || expr.as_ref().is_some_and(|x| expr_calls_non_omp_safe(x))
        }
        Expr::Grad { at, body, .. } => expr_calls_non_omp_safe(at) || stmt_calls_non_omp_safe(body),
        Expr::ParMap { iter, body, .. } => {
            expr_calls_non_omp_safe(iter) || stmt_calls_non_omp_safe(body)
        }
        Expr::Int(_)
        | Expr::Float(_)
        | Expr::Bool(_)
        | Expr::Str(_)
        | Expr::Null
        | Expr::Var(_) => false,
    }
}

fn wrap_foreign_code(lang: &str, env_args: &[(String, Expr)], code: &str) -> String {
    match lang {
        "python" => {
            let mut pre = String::from(
                "import sys as _vx_sys, os as _vx_os, json as _vx_json\n\
                 _vx_raw = _vx_sys.stdin.read()\n\
                 _vx_in = _vx_json.loads(_vx_raw) if _vx_raw.strip() else {}\n\
                 def vx_return(_v):\n\
                 \t_b = _vx_json.dumps(_v).encode('utf-8')\n\
                 \t_vx_os.write(int(_vx_os.environ.get('VELOX_RET_FD', '3')), _b)\n\
                 for _k, _v in _vx_in.items():\n\
                 \t_vx_os.environ[_k] = ('true' if _v else 'false') if isinstance(_v, bool) else (str(_v) if not isinstance(_v, (dict, list)) else _vx_json.dumps(_v))\n\
                 \tglobals()[_k] = _v\n",
            );
            pre.push_str(code);
            pre
        }
        "js" | "ts" => {
            let mut pre = String::from(
                "const _vx_fs = require('fs');\n\
                 const _vx_raw = _vx_fs.readFileSync(0, 'utf8');\n\
                 const _vx_in = _vx_raw.trim() ? JSON.parse(_vx_raw) : {};\n\
                 function vx_return(_v) { _vx_fs.writeSync(Number(process.env.VELOX_RET_FD || '3'), JSON.stringify(_v)); }\n\
                 for (const [_k, _v] of Object.entries(_vx_in)) { process.env[_k] = (typeof _v === 'object' && _v !== null) ? JSON.stringify(_v) : String(_v); }\n",
            );
            for (k, _) in env_args {
                pre.push_str(&format!("let {k} = _vx_in[\"{k}\"];\n"));
            }
            pre.push_str(code);
            pre
        }
        "ruby" => {
            let mut pre = String::from(
                "require 'json'\n\
                 _vx_raw = STDIN.read\n\
                 _vx_in = _vx_raw.strip.empty? ? {} : JSON.parse(_vx_raw)\n\
                 def vx_return(v)\n\
                   IO.for_fd(ENV.fetch('VELOX_RET_FD', '3').to_i).write(JSON.generate(v))\n\
                 end\n",
            );
            for (k, _) in env_args {
                pre.push_str(&format!("{k} = _vx_in[\"{k}\"]\n"));
            }
            pre.push_str(code);
            pre
        }
        "lua" => {
            let mut pre = String::from(
                "local VELOX_INPUT_JSON = io.read('*a') or '{}'\n\
                 local function vx_return(v)\n\
                   local fd = os.getenv('VELOX_RET_FD') or '3'\n\
                   local f = io.open('/dev/fd/' .. fd, 'w')\n\
                   if f then f:write(tostring(v)); f:close() end\n\
                 end\n",
            );
            pre.push_str(code);
            pre
        }
        "r" => {
            let mut pre = String::from(
                "vx_input_json <- paste(readLines('stdin', warn=FALSE), collapse='')\n\
                 vx_return <- function(v) { con <- file(paste0('/dev/fd/', Sys.getenv('VELOX_RET_FD', '3')), 'wb'); writeLines(as.character(v), con, sep=''); close(con) }\n",
            );
            pre.push_str(code);
            pre
        }
        "julia" => {
            let mut pre = String::from(
                "const VELOX_INPUT_JSON = read(stdin, String)\n\
                 function vx_return(v); open(\"/dev/fd/$(get(ENV, \"VELOX_RET_FD\", \"3\"))\", \"w\") do f; write(f, string(v)); end; end\n",
            );
            pre.push_str(code);
            pre
        }
        "sh" => {
            let mut pre = String::from("VELOX_INPUT_JSON=$(cat)\n");
            pre.push_str("vx_return() { printf '%s' \"$1\" >&3; }\n");
            if !env_args.is_empty() {
                pre.push_str(
                    "if command -v python3 >/dev/null 2>&1; then eval \"$(printf '%s' \"$VELOX_INPUT_JSON\" | python3 -c 'import sys,json,shlex\nd=json.loads(sys.stdin.read() or \"{}\")\nfor k,v in d.items():\n s=(\"true\" if v else \"false\") if isinstance(v,bool) else (json.dumps(v) if isinstance(v,(dict,list)) else str(v))\n print(f\"export {k}={shlex.quote(s)}\")')\"; fi\n",
                );
            }
            pre.push_str(code);
            pre
        }
        "c" => {
            if code.contains("main(") || code.contains("main (") {
                code.to_string()
            } else {
                format!(
                    "#include <stdio.h>\n#include <stdlib.h>\n#include <stdint.h>\n#include <string.h>\n#include <unistd.h>\n#include <math.h>\nstatic void vx_return_raw(const char *s) {{ int fd = getenv(\"VELOX_RET_FD\") ? atoi(getenv(\"VELOX_RET_FD\")) : 3; (void)write(fd, s, strlen(s)); }}\nint main(void) {{\n{}\nreturn 0;\n}}\n",
                    code
                )
            }
        }
        "cpp" => {
            if code.contains("main(") || code.contains("main (") {
                code.to_string()
            } else {
                format!(
                    "#include <iostream>\n#include <string>\n#include <vector>\n#include <cmath>\n#include <unistd.h>\n#include <cstring>\n#include <cstdlib>\nstatic void vx_return_raw(const char *s) {{ int fd = getenv(\"VELOX_RET_FD\") ? atoi(getenv(\"VELOX_RET_FD\")) : 3; (void)write(fd, s, strlen(s)); }}\nint main() {{\n{}\nreturn 0;\n}}\n",
                    code
                )
            }
        }
        "rust" => {
            if code.contains("fn main(") || code.contains("fn main (") {
                code.to_string()
            } else {
                format!("fn main() {{\n{}\n}}\n", code)
            }
        }
        "go" => {
            if code.contains("package main") {
                code.to_string()
            } else {
                format!(
                    "package main\nimport \"fmt\"\nfunc main() {{\n{}\n_ = fmt.Sprintf\n}}\n",
                    code
                )
            }
        }
        "java" => {
            if code.contains("class VeloxForeign") {
                code.to_string()
            } else {
                format!(
                    "public class VeloxForeign {{\npublic static void main(String[] args) throws Exception {{\n{}\n}}\n}}\n",
                    code
                )
            }
        }
        _ => code.to_string(),
    }
}

fn stdlib_builtin_ret_ty(name: &str) -> Option<Ty> {
    match name {
        "str_trim_start"
        | "str_trim_end"
        | "str_upper"
        | "str_lower"
        | "str_replace"
        | "str_repeat"
        | "path_dirname"
        | "path_ext"
        | "path_stem"
        | "path_join"
        | "path_normalize"
        | "path_with_ext"
        | "base64_decode"
        | "base64_url_encode"
        | "base64_url_decode"
        | "base64_encode_nopad"
        | "hex_encode"
        | "hex_decode"
        | "url_decode"
        | "url_scheme"
        | "url_host"
        | "url_path"
        | "url_query"
        | "env_get_or"
        | "env_home"
        | "env_tmp_dir"
        | "env_user"
        | "env_path"
        | "os_arch"
        | "os_cwd"
        | "os_hostname"
        | "hash_fnv1a_hex"
        | "hash_crc32_hex"
        | "crypto_xor"
        | "uuid_nil"
        | "uuid_max"
        | "uuid_compact"
        | "uuid_upper"
        | "uuid_lower"
        | "input"
        | "input_line"
        | "csv_row"
        | "csv_field"
        | "csv_cell"
        | "csv_header"
        | "csv_escape"
        | "csv_join2"
        | "csv_join3"
        | "rand_hex"
        | "toml_get_str"
        | "toml_kv_line"
        | "toml_section_header"
        | "cli_arg"
        | "cli_pos_arg"
        | "cli_program"
        | "cli_opt" => Some(Ty::Str),
        "str_starts_with"
        | "str_ends_with"
        | "str_contains"
        | "path_is_abs"
        | "path_is_rel"
        | "path_has_ext"
        | "base64_is_valid"
        | "url_is_http"
        | "url_is_https"
        | "net_is_ipv4"
        | "time_is_leap_year"
        | "env_has"
        | "env_set"
        | "env_unset"
        | "env_is_set_nonempty"
        | "os_is_unix"
        | "crypto_const_eq"
        | "crypto_is_hex"
        | "regex_match_icase"
        | "regex_is_valid"
        | "regex_is_email"
        | "regex_is_digits"
        | "regex_is_alpha"
        | "regex_is_alnum"
        | "uuid_is_valid"
        | "uuid_is_nil"
        | "csv_is_valid"
        | "log_is_enabled"
        | "bit_get"
        | "bit_is_pow2"
        | "rand_bool"
        | "rand_chance"
        | "toml_get_bool"
        | "toml_has_key"
        | "toml_has_section"
        | "toml_is_valid"
        | "cli_has_flag"
        | "cli_has_opt"
        | "cli_is_flag" => Some(Ty::Bool),
        "base64_encoded_len"
        | "base64_decoded_len"
        | "url_port"
        | "time_unix_sec"
        | "time_unix_ns"
        | "time_mono_ms"
        | "time_mono_ns"
        | "time_days_in_month"
        | "time_elapsed_ms"
        | "time_current_year"
        | "os_pid"
        | "os_ppid"
        | "os_uid"
        | "os_gid"
        | "os_cpu_count"
        | "hash_djb2"
        | "hash_sdbm"
        | "hash_crc32"
        | "crypto_rand_u64"
        | "regex_find_pos"
        | "regex_find_end"
        | "regex_count"
        | "uuid_version"
        | "uuid_variant"
        | "csv_row_count"
        | "csv_col_count"
        | "log_get_level"
        | "bit_popcount"
        | "bit_clz"
        | "bit_ctz"
        | "bit_rotl"
        | "bit_rotr"
        | "bit_set"
        | "bit_clear"
        | "bit_toggle"
        | "rand_u64"
        | "rand_sign"
        | "rand_range"
        | "rand_dice"
        | "toml_get_int"
        | "toml_count_keys"
        | "toml_count_sections"
        | "cli_argc"
        | "cli_pos_count"
        | "cli_opt_int" => Some(Ty::I64),
        "rand_f64" | "rand_normal" => Some(Ty::F64),
        "time_sleep_ms" | "log_info" | "log_warn" | "log_error" | "log_debug" | "log_trace"
        | "log_fatal_msg" | "log_set_level" | "log_kv" | "rand_seed" => Some(Ty::Void),
        _ => None,
    }
}

fn is_stdlib_rt_fn(name: &str) -> bool {
    stdlib_builtin_ret_ty(name).is_some()
}

fn try_emit_dual(
    expr: &Expr,
    var: &str,
    seed_var: &str,
    var_ty: &HashMap<String, Ty>,
) -> Option<String> {
    match strip_located(expr) {
        Expr::Int(n) => Some(format!("((velox_dual){{ {}.0, 0.0 }})", n)),
        Expr::Float(f) => Some(format!("((velox_dual){{ {:.17}, 0.0 }})", f)),
        Expr::Var(name) => {
            if name == var {
                Some(seed_var.to_string())
            } else if matches!(var_ty.get(name), Some(Ty::I64 | Ty::F64)) {
                Some(format!(
                    "((velox_dual){{ (double){}, 0.0 }})",
                    c_var_name(name)
                ))
            } else {
                None
            }
        }
        Expr::Neg(inner) => {
            let a = try_emit_dual(inner, var, seed_var, var_ty)?;
            Some(format!("vd_neg({})", a))
        }
        Expr::Bin(lhs, op, rhs) => {
            let a = try_emit_dual(lhs, var, seed_var, var_ty)?;
            let b = try_emit_dual(rhs, var, seed_var, var_ty)?;
            let f = match op {
                BinOp::Add => "vd_add",
                BinOp::Sub => "vd_sub",
                BinOp::Mul => "vd_mul",
                BinOp::Div => "vd_div",
                _ => return None,
            };
            Some(format!("{}({}, {})", f, a, b))
        }
        Expr::Call(name, args) if args.len() == 1 && args[0].name.is_none() && !args[0].spread => {
            let a = try_emit_dual(&args[0].value, var, seed_var, var_ty)?;
            let f = match name.as_str() {
                "sin" => "vd_sin",
                "cos" => "vd_cos",
                "exp" => "vd_exp",
                "log" => "vd_log",
                "sqrt" => "vd_sqrt",
                "tanh" => "vd_tanh",
                "abs" => "vd_abs",
                _ => return None,
            };
            Some(format!("{}({})", f, a))
        }
        _ => None,
    }
}

fn strip_outer_parens(s: &str) -> &str {
    let mut cur = s.trim();
    while cur.starts_with('(') && cur.ends_with(')') {
        if cur.starts_with("({") && cur.ends_with("})") {
            break;
        }
        let mut depth = 0i32;
        let mut wraps_all = true;
        let mut in_quote: Option<char> = None;
        let mut escaped = false;
        for (i, ch) in cur.char_indices() {
            if let Some(q) = in_quote {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == q {
                    in_quote = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' => in_quote = Some(ch),
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && i + ch.len_utf8() < cur.len() {
                        wraps_all = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps_all && depth == 0 {
            cur = cur[1..cur.len() - 1].trim();
        } else {
            break;
        }
    }
    cur
}

#[cfg(test)]
mod c_string_escape_tests {
    use super::escape_c_string;

    #[test]
    fn escapes_quotes_slashes_and_control_characters() {
        let input = "a\\\"b\n\r\t\0\u{0001}7";
        assert_eq!(escape_c_string(input), r#"a\\\"b\n\r\t\000\0017"#);
    }

    #[test]
    fn escapes_unicode_control_characters_as_utf8_bytes() {
        assert_eq!(escape_c_string("\u{0085}"), r"\302\205");
    }

    #[test]
    fn preserves_printable_unicode() {
        assert_eq!(escape_c_string("Velox 中文 🚀"), "Velox 中文 🚀");
    }
}
