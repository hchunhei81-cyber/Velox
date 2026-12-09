use crate::ast::*;
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
struct CLoopFrame {
    velox_label: Option<String>,
    cont_c_label: String,
    brk_c_label: String,
    res_var: Option<String>,
}

pub struct CEmitter {
    out: String,
    fn_ret: HashMap<String, Ty>,
<<<<<<< HEAD
    fn_defaults: HashMap<String, Vec<Option<Expr>>>,
=======
    fn_defs: HashMap<String, Vec<(String, Ty, Option<Expr>)>>,
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
    var_ty: HashMap<String, Ty>, // Local variable types in the current function
    struct_fields: HashMap<String, HashMap<String, Ty>>,
    enum_defs: HashMap<String, EnumDef>,
    defer_stack: Vec<Vec<Stmt>>,
    loop_labels: Vec<CLoopFrame>,
    error: Option<String>,
    current_fn: String,
    temp_counter: usize,
    extern_fns: HashSet<String>,
}

impl CEmitter {
    pub fn new() -> Self {
        Self {
            out: String::new(),
            fn_ret: HashMap::new(),
<<<<<<< HEAD
            fn_defaults: HashMap::new(),
=======
            fn_defs: HashMap::new(),
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
            var_ty: HashMap::new(),
            struct_fields: HashMap::new(),
            enum_defs: HashMap::new(),
            defer_stack: Vec::new(),
            loop_labels: Vec::new(),
            error: None,
            current_fn: String::new(),
            temp_counter: 0,
            extern_fns: HashSet::new(),
        }
    }

    pub fn emit(&mut self, p: &Program) -> Result<String, String> {
        self.extern_fns = p
            .fns
            .iter()
            .filter(|f| f.is_extern)
            .map(|f| f.name.clone())
            .collect();

        self.out
<<<<<<< HEAD
            .push_str("#include <stdio.h>\n#include <stdint.h>\n#include <stdbool.h>\n#include <stdlib.h>\n#include <string.h>\n\n");
        self.out.push_str("typedef const char* velox_str;\n\n");
        self.out.push_str("typedef struct { bool is_some; union { int64_t i64; double f64; bool boolean; velox_str str; } value; } velox_option;\n\n");
=======
            .push_str("#include <stdio.h>\n#include <stdint.h>\n#include <stdbool.h>\n#include <stdlib.h>\n\n");
        self.out.push_str("typedef const char* velox_str;\n");
        self.out.push_str(
            "static void velox_panic(const char *msg) { fprintf(stderr, \"PANIC: %s\\n\", msg); exit(1); }\n",
        );
        self.out.push_str(
            "typedef struct { int64_t start; int64_t end; bool inclusive; } velox_range;\n",
        );
        self.out.push_str(
            "static bool velox_range_contains(velox_range r, int64_t x) { return x >= r.start && (r.inclusive ? x <= r.end : x < r.end); }\n",
        );
        self.out.push_str(
            "static int64_t velox_range_len(velox_range r) { if (r.inclusive) { return r.end >= r.start ? (r.end - r.start + 1) : 0; } return r.end > r.start ? (r.end - r.start) : 0; }\n\n",
        );
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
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
                                double *argv) {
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
        PyObject *value = PyFloat_FromDouble(argv[i]);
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
                self.out
                    .push_str(&format!("typedef struct {} {{\n  int tag;\n  union {{\n", cname));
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
                    self.out.push_str(&format!("typedef struct {} {{\n", c_name));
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
                let cname = c_ty(cty);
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
                            self.out.push_str(&format!("typedef struct {} {{\n  bool is_ok;\n  union {{\n", cname));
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
                            self.out.push_str(&format!("typedef struct {} {{\n  int tag;\n  union {{\n", cname));
                            for (i, v) in variants.iter().enumerate() {
                                if *v != Ty::Void {
                                    self.out.push_str(&format!("    {} v{};\n", c_ty(v), i));
                                }
                            }
                            self.out.push_str(&format!("  }} data;\n}} {};\n", cname));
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
<<<<<<< HEAD
            self.fn_defaults.insert(f.name.clone(), f.defaults.clone());
=======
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
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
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

        // Emit function bodies
        for f in &p.fns {
            if f.is_extern {
                continue;
            }
            self.var_ty.clear();
            self.defer_stack.clear();
            self.loop_labels.clear();
            self.current_fn = f.name.clone();
            for (pn, pt) in &f.params {
                self.var_ty.insert(pn.clone(), pt.clone());
            }
            if f.name == "main" {
                self.out.push_str("int main() {\n");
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
                self.out.push_str(&format!(
                    "{} {}({}) {{\n",
                    c_ty(&f.ret),
                    self.c_fn_name(&f.name),
                    params.join(", ")
                ));
                for s in &f.body {
                    self.emit_stmt(s, 1);
                }
                if f.ret == Ty::Void {
                    self.emit_defers(1);
                }
                self.out.push_str("}\n");
            }
        }
        if let Some(err) = self.error.take() {
            Err(err)
        } else {
            Ok(self.out.clone())
        }
    }

    fn c_fn_name(&self, name: &str) -> String {
        if name == "main" || self.extern_fns.contains(name) {
            name.to_string()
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
                let sf = self.struct_fields.get(struct_name).cloned().unwrap_or_default();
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
                self.out.push_str(&format!("{}*({}) = {};\n", pad, lhs, rhs));
            }
            Stmt::FieldAssign(target, value) => {
                let target_ty = self.expr_ty(target);
                let lhs = self.expr(target);
                let rhs = self.coerce_expr(value, &target_ty);
                self.out.push_str(&format!("{}{} = {};\n", pad, lhs, rhs));
            }
            Stmt::IndexAssign(base, index, value) => {
                let elem_ty = match self.expr_ty(base) {
                    Ty::List(inner) => *inner,
                    _ => Ty::I64,
                };
                let sfx = list_suffix(&elem_ty);
                let b = self.expr(base);
                let i = self.expr(index);
                let v = self.coerce_expr(value, &elem_ty);
                self.out.push_str(&format!(
                    "{}velox_list_{}_set({}, {}, {});\n",
                    pad, sfx, b, i, v
                ));
            }
            Stmt::Return(e) => match e {
                Some(e) => {
                    let ret_ty = self
                        .fn_ret
                        .get(&self.current_fn)
                        .cloned()
                        .unwrap_or(Ty::Void);
                    let ex = self.coerce_expr(e, &ret_ty);
                    if self.defer_stack.is_empty() {
                        self.out.push_str(&format!("{}return {};\n", pad, ex));
                    } else {
                        let tmp = self.fresh_temp();
                        self.out
                            .push_str(&format!("{}{} {} = {};\n", pad, c_ty(&ret_ty), tmp, ex));
                        self.emit_defers(ind);
                        self.out.push_str(&format!("{}return {};\n", pad, tmp));
                    }
                }
                None => {
                    self.emit_defers(ind);
                    if self.current_fn == "main" {
                        self.out.push_str(&format!("{}return 0;\n", pad));
                    } else {
                        self.out.push_str(&format!("{}return;\n", pad));
                    }
                }
            },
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
                        self.out.push_str(&format!("{}while ({}) {{\n", pad, cx));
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
                        self.out.push_str(&format!(
                            "{}for (int64_t {} = {}; {} {} {}; {}++) {{\n",
                            pad, cv, s_c, cv, op, e_c, cv
                        ));
                        for st in body {
                            self.emit_stmt(st, ind + 1);
                        }
                        self.out.push_str(&format!("{}{}:;\n", pad, cont_lbl));
                        self.out.push_str(&format!("{}}}\n", pad));
                        self.out.push_str(&format!("{}{}:;\n", pad, brk_lbl));
                        self.loop_labels.pop();
                        self.var_ty = saved;
                    }
                    _ => self.emit_stmt(inner, ind),
                }
            }
            Stmt::Defer(stmts) => {
                self.defer_stack.push(stmts.clone());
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
                self.out.push_str(&format!("{}while ({}) {{\n", pad, cx));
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

        for stmt in body {
            self.emit_stmt(stmt, ind + 2);
        }

        self.out.push_str(&format!("{}  }}\n", pad));
        self.out.push_str(&format!("{}}}\n", pad));
        self.var_ty = saved;
    }

    fn emit_for_each(&mut self, var: &str, iter: &Expr, body: &[Stmt], ind: usize) {
        let pad = "  ".repeat(ind);
        let c_var = c_var_name(var);
        let saved = self.var_ty.clone();
        let iter_ty = self.expr_ty(iter);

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
            for stmt in body {
                self.emit_stmt(stmt, ind + 2);
            }
            self.out.push_str(&format!("{}  }}\n", pad));
            self.out.push_str(&format!("{}}}\n", pad));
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

        for stmt in body {
            self.emit_stmt(stmt, ind + 2);
        }

        self.out.push_str(&format!("{}  }}\n", pad));
        self.out.push_str(&format!("{}}}\n", pad));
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
                Stmt::While(_, b) | Stmt::For { body: b, .. } | Stmt::ForEach { body: b, .. }
                | Stmt::Guard { else_body: b, .. } => {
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
<<<<<<< HEAD
            Expr::Some(inner) => Ty::Option(Box::new(self.expr_ty(inner))),
            Expr::None => Ty::Option(Box::new(Ty::Void)),
            Expr::Ternary(_, yes, _) => self.expr_ty(yes),
=======
            Expr::Ok(inner) => Ty::Result(Box::new(self.expr_ty(inner)), Box::new(Ty::Void)),
            Expr::Err(inner) => Ty::Result(Box::new(Ty::Void), Box::new(self.expr_ty(inner))),
            Expr::Ref(inner) => Ty::Ref(Box::new(self.expr_ty(inner))),
            Expr::MutRef(inner) => Ty::MutRef(Box::new(self.expr_ty(inner))),
            Expr::Deref(inner) => match self.expr_ty(inner) {
                Ty::Ref(t) | Ty::MutRef(t) => *t,
                other => other,
            },
            Expr::Switch(_, arms) => arms
                .first()
                .map(|a| self.expr_ty(&a.value))
                .unwrap_or(Ty::Void),
            Expr::Loop { body, .. } => self.loop_break_ty(body).unwrap_or(Ty::Void),
            Expr::Try(inner) => match self.expr_ty(inner) {
                Ty::Result(ok_t, _) => *ok_t,
                Ty::Option(inner_t) => *inner_t,
                other => other,
            },
            Expr::EnumInit { enum_name, .. } => {
                Ty::Enum(enum_name.clone().unwrap_or_default())
            }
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
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
            Expr::Match(_, arms) => arms
                .first()
                .map(|arm| self.expr_ty(&arm.value))
                .unwrap_or(Ty::I64),
            Expr::EnumVariant { enum_name, .. } => Ty::Enum(enum_name.clone()),
            Expr::Int(_) => Ty::I64,
            Expr::Float(_) => Ty::F64,
            Expr::Bool(_) => Ty::Bool,
            Expr::Null => Ty::Option(Box::new(Ty::Void)),
            Expr::Not(_) => Ty::Bool,
            Expr::Neg(inner) => self.expr_ty(inner),
            Expr::Str(_) => Ty::Str,
<<<<<<< HEAD
            Expr::Array(_) => Ty::ArrayI64,
            Expr::Index(_, _) => Ty::I64,
            Expr::Slice(_, _, _) => Ty::Str,
            Expr::Var(n) => self.var_ty.get(n).cloned().unwrap_or(Ty::I64),
            Expr::MethodCall(receiver, method, _) if method == "unwrap" => {
                match self.expr_ty(receiver) {
                    Ty::Option(inner) => *inner,
                    _ => Ty::I64,
                }
            }
            Expr::MethodCall(_, method, _) => match method.as_str() {
                "contains" => Ty::Bool,
                "push" => Ty::Void,
                "pop" | "len" => Ty::I64,
=======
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
            Expr::Tuple(items) => {
                Ty::Tuple(items.iter().map(|item| self.expr_ty(item)).collect())
            }
            Expr::Index(base, _) => match self.expr_ty(base) {
                Ty::List(inner) => *inner,
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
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
            Expr::Call(n, _) => {
                if n == "assert" || n == "panic" {
                    return Ty::Void;
                }
                self.fn_ret.get(n).cloned().unwrap_or(Ty::I64)
            }
            Expr::PythonCall { .. } => Ty::F64,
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
                    let values: Vec<String> =
                        items.iter().map(|item| self.coerce_expr(item, &Ty::Any)).collect();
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
            Expr::Ternary(cond, yes, no) => {
                let res_ty = self.expr_ty(e);
                let c = self.expr(cond);
                let y = self.coerce_expr(yes, &res_ty);
                let n = self.coerce_expr(no, &res_ty);
                format!("({} ? {} : {})", c, y, n)
            }
            Expr::Match(scrutinee, arms) => {
                let selector = self.expr(scrutinee);
                let mvar = format!("velox_match_value_{}", self.temp_counter);
                self.temp_counter += 1;
                let mut fallback = "0".to_string();
<<<<<<< HEAD
                for (pattern, value) in arms.iter().rev() {
                    let branch = self.expr(value);
                    match pattern {
                        MatchPattern::Int(n) => {
                            fallback =
                                format!("(velox_match_value == {} ? {} : {})", n, branch, fallback)
                        }
                        MatchPattern::EnumVariant { tag, .. } => {
                            fallback = format!(
                                "(velox_match_value == {} ? {} : {})",
                                tag, branch, fallback
                            )
                        }
                        MatchPattern::Wildcard => fallback = branch,
=======

                for arm in arms.iter().rev() {
                    let saved = self.var_ty.clone();
                    if let MatchPattern::Bind(ref name) = arm.pattern {
                        self.var_ty.insert(name.clone(), Ty::I64);
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
                    }
                    let branch = self.expr(&arm.value);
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
                        MatchPattern::Bind(name) => {
                            let bvar = c_var_name(name);
                            match guard_expr {
                                Some(g) => format!(
                                    "({{ int64_t {} = {}; ({} ? {} : {}); }})",
                                    bvar, mvar, g, branch, fallback
                                ),
                                None => format!(
                                    "({{ int64_t {} = {}; {}; }})",
                                    bvar, mvar, branch
                                ),
                            }
                        }
                        MatchPattern::Wildcard => match guard_expr {
                            Some(g) => format!("(({}) ? {} : {})", g, branch, fallback),
                            None => branch,
                        },
                    };
                }
                format!(
                    "({{ int64_t {} = (int64_t)({}); {}; }})",
                    mvar, selector, fallback
                )
            }
            Expr::EnumVariant { tag, .. } => tag.to_string(),
            Expr::Not(inner) => format!("(!{})", self.expr(inner)),
            Expr::Neg(inner) => {
                let value = self.expr(inner);
                if self.expr_ty(inner) == Ty::I64 {
                    format!("velox_i64_neg((int64_t)({}))", value)
                } else {
                    format!("(-{})", value)
                }
            }
            Expr::Int(n) => n.to_string(),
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
            Expr::Str(s) => format!("\"{}\"", escape_c_string(s)),
            Expr::Some(inner) => {
                let field = match self.expr_ty(inner) {
                    Ty::I64 | Ty::Enum(_) => "i64",
                    Ty::F64 => "f64",
                    Ty::Bool => "boolean",
                    Ty::Str => "str",
                    other => {
                        self.error = Some(format!("unsupported Option payload type: {:?}", other));
                        "i64"
                    }
                };
                let value = self.expr(inner);
                format!(
                    "((velox_option){{ .is_some = true, .value.{} = {} }})",
                    field, value
                )
            }
            Expr::None => "((velox_option){ .is_some = false })".into(),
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
                let base_ty = self.expr_ty(base);
                match base_ty {
                    Ty::Str => format!("velox_str_byte_at({}, {})", self.expr(base), self.expr(index)),
                    Ty::List(inner) => format!(
                        "velox_list_{}_get({}, {})",
                        list_suffix(&inner),
                        self.expr(base),
                        self.expr(index)
                    ),
                    _ => format!("velox_list_i64_get({}, {})", self.expr(base), self.expr(index)),
                }
            }
            Expr::Slice(base, start, end, inclusive) => {
                let base_ty = self.expr_ty(base);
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
                        self.expr(base),
                        self.expr(start),
                        end_expr
                    ),
                    _ => format!(
                        "velox_str_slice({}, {}, {})",
                        self.expr(base),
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
            Expr::Field(base, field) => format!("({}).{}", self.expr(base), c_field_name(field)),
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
                let values: Vec<String> = args
                    .iter()
                    .map(|arg| format!("(double)({})", self.expr(arg)))
                    .collect();
                format!(
                    "velox_py_call_f64(\"{}\", \"{}\", {}, (double[]){{{}}})",
                    escape_c_string(module),
                    escape_c_string(function),
                    args.len(),
                    values.join(", ")
                )
            }
            Expr::MethodCall(receiver, method, args) => {
<<<<<<< HEAD
                if method == "unwrap" {
                    let field = match self.expr_ty(receiver) {
                        Ty::Option(inner) => match *inner {
                            Ty::I64 | Ty::Enum(_) => "i64",
                            Ty::F64 => "f64",
                            Ty::Bool => "boolean",
                            Ty::Str => "str",
                            other => {
                                self.error =
                                    Some(format!("unsupported Option payload type: {:?}", other));
                                "i64"
                            }
                        },
                        _ => "i64",
                    };
                    let value = self.expr(receiver);
                    let temp = format!("velox_option_tmp_{}", self.temp_counter);
                    self.temp_counter += 1;
                    return format!(
                        "({{ velox_option {} = {}; if (!{}.is_some) velox_runtime_fail(\"called unwrap on None\"); {}.value.{}; }})",
                        temp, value, temp, temp, field
                    );
                }
=======
                let recv_ty = self.expr_ty(receiver);
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
                let handle = self.expr(receiver);
                if recv_ty == Ty::Range {
                    return match method.as_str() {
                        "contains" => format!("velox_range_contains({}, {})", handle, self.expr(&args[0])),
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
                        _ => format!("(void)({})", value),
                    };
                }
<<<<<<< HEAD
                let mut a: Vec<String> = args.iter().map(|a| self.expr(a)).collect();
                if let Some(defaults) = self.fn_defaults.get(n).cloned() {
                    for default in defaults.iter().skip(args.len()) {
                        if let Some(value) = default {
                            a.push(self.expr(value));
                        }
                    }
                }
=======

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
                    || meta
                        .as_ref()
                        .map(|m| args.len() < m.len())
                        .unwrap_or(false);

                if needs_binding {
                    if let Some(params) = meta {
                        let mut ordered: Vec<Option<Expr>> = vec![None; params.len()];
                        let mut pos = 0usize;
                        for arg in args {
                            if let Some(ref aname) = arg.name {
                                if let Some(idx) = params.iter().position(|(pn, _, _)| pn == aname) {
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
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
                format!("{}({})", self.c_fn_name(n), a.join(", "))
            }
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
        Ty::F64 => "f64".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "str".into(),
        Ty::Void => "void".into(),
        Ty::Any => "any".into(),
        Ty::List(inner) => format!("list_{}", ty_mangle_tag(inner)),
        Ty::Struct(name) => {
            let hex: String = name.bytes().map(|b| format!("{:02x}", b)).collect();
            format!("S{}", hex)
        }
        Ty::Tuple(elems) => {
            let parts: Vec<String> = elems.iter().map(ty_mangle_tag).collect();
            format!("T{}_{}", elems.len(), parts.join("_"))
        }
    }
}

fn tuple_c_name(elems: &[Ty]) -> String {
    let parts: Vec<String> = elems.iter().map(ty_mangle_tag).collect();
    format!("velox_tup_{}", parts.join("_"))
}

fn option_c_name(inner: &Ty) -> String {
    format!("velox_opt_{}", ty_mangle_tag(inner))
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
        Expr::Spread(inner) => {
            collect_expr_tuples(inner, var_ty, struct_fields, fn_ret, seen, out)
        }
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
            collect_expr_tuples(base, var_ty, struct_fields, fn_ret, seen, out);
            collect_expr_tuples(idx, var_ty, struct_fields, fn_ret, seen, out);
            Ty::I64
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
            Stmt::Return(Some(e)) => {
                collect_expr_tuples(e, var_ty, struct_fields, fn_ret, seen, out);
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
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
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
    for st in &p.structs {
        for (_, ty) in &st.fields {
            register_tuple_ty(ty, &mut seen, &mut out);
        }
    }
    for f in &p.fns {
        for (_, ty) in &f.params {
            register_tuple_ty(ty, &mut seen, &mut out);
        }
        register_tuple_ty(&f.ret, &mut seen, &mut out);
        let mut var_ty = HashMap::new();
        for (n, ty) in &f.params {
            var_ty.insert(n.clone(), ty.clone());
        }
        collect_stmt_tuples(&f.body, &mut var_ty, struct_fields, fn_ret, &mut seen, &mut out);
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
<<<<<<< HEAD
        Ty::I64 | Ty::ArrayI64 | Ty::Enum(_) => "int64_t".into(),
=======
        Ty::I64 | Ty::List(_) => "int64_t".into(),
        Ty::Range => "velox_range".into(),
        Ty::Option(inner) => option_c_name(inner),
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
        Ty::F64 => "double".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "velox_str".into(),
        Ty::Option(_) => "velox_option".into(),
        Ty::Void => "void".into(),
        Ty::Any => "velox_any".into(),
        Ty::Struct(name) => c_struct_name(name),
        Ty::Tuple(elems) => tuple_c_name(elems),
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

            Stmt::Break | Stmt::Continue => {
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

            Stmt::ParallelFor { .. } => {
                return Err(
                    "E0605: nested parallel for loops are not currently supported".to_string(),
                );
            }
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
<<<<<<< HEAD
        Expr::Some(inner) => count_parallel_reads(inner, outer, locals, access),
        Expr::Array(items) => {
=======
        Expr::Range { start, end, .. } => {
            count_parallel_reads(start, outer, locals, access);
            count_parallel_reads(end, outer, locals, access);
        }
        Expr::Array(items) | Expr::Tuple(items) => {
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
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
<<<<<<< HEAD
        Expr::Int(_)
        | Expr::Float(_)
        | Expr::Bool(_)
        | Expr::Str(_)
        | Expr::None
        | Expr::EnumVariant { .. } => {}
=======
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Null | Expr::Str(_) => {}
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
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
<<<<<<< HEAD
        Expr::Some(inner) => count_var_occurrences(inner, target),
        Expr::Array(items) => items
=======
        Expr::Range { start, end, .. } => {
            count_var_occurrences(start, target) + count_var_occurrences(end, target)
        }
        Expr::Array(items) | Expr::Tuple(items) => items
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
            .iter()
            .map(|item| count_var_occurrences(item, target))
            .sum(),
        Expr::Spread(inner) => count_var_occurrences(inner, target),
        Expr::StructInit(_, fields) => fields
            .iter()
            .map(|(_, e)| count_var_occurrences(e, target))
            .sum(),
<<<<<<< HEAD
        Expr::Int(_)
        | Expr::Float(_)
        | Expr::Bool(_)
        | Expr::Str(_)
        | Expr::None
        | Expr::EnumVariant { .. } => 0,
=======
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Null | Expr::Str(_) => 0,
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
    }
}

impl Default for CEmitter {
    fn default() -> Self {
        Self::new()
    }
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
