#include <stdio.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdlib.h>

typedef const char *velox_str;

#include <string.h>

static void velox_runtime_fail(const char *message)
{
    fprintf(stderr, "Velox runtime error: %s\n", message);
    exit(EXIT_FAILURE);
}

static velox_str velox_read_file(velox_str path)
{
    FILE *file = fopen(path, "rb");
    if (!file)
        velox_runtime_fail("cannot open file for reading");
    if (fseek(file, 0, SEEK_END) != 0)
        velox_runtime_fail("cannot seek input file");
    long size = ftell(file);
    if (size < 0)
        velox_runtime_fail("cannot determine input file size");
    if (fseek(file, 0, SEEK_SET) != 0)
        velox_runtime_fail("cannot rewind input file");

    char *buffer = (char *)malloc((size_t)size + 1);
    if (!buffer)
        velox_runtime_fail("out of memory reading file");
    size_t count = fread(buffer, 1, (size_t)size, file);
    bool failed = count != (size_t)size || ferror(file);
    fclose(file);
    if (failed)
        velox_runtime_fail("failed to read input file");
    if (memchr(buffer, '\0', count))
        velox_runtime_fail("input file contains an embedded NUL byte");
    buffer[count] = '\0';
    return buffer;
}

static bool velox_write_file(velox_str path, velox_str content)
{
    FILE *file = fopen(path, "wb");
    if (!file)
        return false;
    size_t length = strlen(content);
    size_t written = fwrite(content, 1, length, file);
    int close_result = fclose(file);
    return written == length && close_result == 0;
}

static int64_t velox_str_len(velox_str value)
{
    return (int64_t)strlen(value);
}

static int64_t velox_str_byte_at(velox_str value, int64_t index)
{
    size_t length = strlen(value);
    if (index < 0 || (uint64_t)index >= length)
        velox_runtime_fail("string byte index out of bounds");
    return (int64_t)(unsigned char)value[index];
}

static int64_t velox_str_byte_at_fast(velox_str value, int64_t index, int64_t length)
{
    if (index < 0 || length < 0 || index >= length)
        velox_runtime_fail("string byte index out of bounds");
    return (int64_t)(unsigned char)value[index];
}

static velox_str velox_str_slice(velox_str value, int64_t start, int64_t end)
{
    size_t length = strlen(value);
    if (start < 0 || end < start || (uint64_t)end > length)
        velox_runtime_fail("invalid string slice bounds");
    size_t count = (size_t)(end - start);
    char *result = (char *)malloc(count + 1);
    if (!result)
        velox_runtime_fail("out of memory slicing string");
    memcpy(result, value + start, count);
    result[count] = '\0';
    return result;
}

static velox_str velox_str_concat(velox_str left, velox_str right)
{
    size_t a = strlen(left), b = strlen(right);
    if (a > SIZE_MAX - b - 1)
        velox_runtime_fail("string concatenation size overflow");
    char *result = (char *)malloc(a + b + 1);
    if (!result)
        velox_runtime_fail("out of memory concatenating strings");
    memcpy(result, left, a);
    memcpy(result + a, right, b + 1);
    return result;
}

static bool velox_str_eq(velox_str left, velox_str right)
{
    return strcmp(left, right) == 0;
}

typedef struct
{
    int64_t *data;
    size_t len;
    size_t cap;
} velox_i64_list;

static velox_i64_list *velox_get_i64_list(int64_t handle)
{
    velox_i64_list *list = (velox_i64_list *)(intptr_t)handle;
    if (!list)
        velox_runtime_fail("invalid integer list handle");
    return list;
}

static int64_t velox_list_i64_new(void)
{
    velox_i64_list *list = (velox_i64_list *)calloc(1, sizeof(*list));
    if (!list)
        velox_runtime_fail("out of memory creating integer list");
    return (int64_t)(intptr_t)list;
}

static void velox_list_i64_push(int64_t handle, int64_t value)
{
    velox_i64_list *list = velox_get_i64_list(handle);
    if (list->len == list->cap)
    {
        size_t next = list->cap ? list->cap * 2 : 8;
        if (next < list->cap || next > SIZE_MAX / sizeof(int64_t))
            velox_runtime_fail("integer list capacity overflow");
        int64_t *data = (int64_t *)realloc(list->data, next * sizeof(int64_t));
        if (!data)
            velox_runtime_fail("out of memory growing integer list");
        list->data = data;
        list->cap = next;
    }
    list->data[list->len++] = value;
}

static int64_t velox_list_i64_get(int64_t handle, int64_t index)
{
    velox_i64_list *list = velox_get_i64_list(handle);
    if (index < 0 || (uint64_t)index >= list->len)
        velox_runtime_fail("integer list index out of bounds");
    return list->data[index];
}

static void velox_list_i64_set(int64_t handle, int64_t index, int64_t value)
{
    velox_i64_list *list = velox_get_i64_list(handle);
    if (index < 0 || (uint64_t)index >= list->len)
        velox_runtime_fail("integer list index out of bounds");
    list->data[index] = value;
}

static int64_t velox_list_i64_len(int64_t handle)
{
    velox_i64_list *list = velox_get_i64_list(handle);
    if (list->len > INT64_MAX)
        velox_runtime_fail("integer list length overflow");
    return (int64_t)list->len;
}

static void velox_i64_fail(const char *operation)
{
    fprintf(stderr, "Velox runtime error: %s\n", operation);
    exit(EXIT_FAILURE);
}

static int64_t velox_i64_add(int64_t a, int64_t b)
{
    int64_t result;
    if (__builtin_add_overflow(a, b, &result))
        velox_i64_fail("i64 addition overflow");
    return result;
}

static int64_t velox_i64_sub(int64_t a, int64_t b)
{
    int64_t result;
    if (__builtin_sub_overflow(a, b, &result))
        velox_i64_fail("i64 subtraction overflow");
    return result;
}

static int64_t velox_i64_mul(int64_t a, int64_t b)
{
    int64_t result;
    if (__builtin_mul_overflow(a, b, &result))
        velox_i64_fail("i64 multiplication overflow");
    return result;
}

static int64_t velox_i64_div(int64_t a, int64_t b)
{
    if (b == 0)
        velox_i64_fail("i64 division by zero");
    if (a == INT64_MIN && b == -1)
        velox_i64_fail("i64 division overflow");
    return a / b;
}

static int64_t velox_i64_mod(int64_t a, int64_t b)
{
    if (b == 0)
        velox_i64_fail("i64 modulo by zero");
    if (a == INT64_MIN && b == -1)
        return 0;
    return a % b;
}

static int64_t velox_i64_neg(int64_t a)
{
    if (a == INT64_MIN)
        velox_i64_fail("i64 negation overflow");
    return -a;
}

int64_t vxf_6865617679(int64_t vxv_78);

int64_t vxf_6865617679(int64_t vxv_78)
{
    int64_t vxv_73 = 0;
    int64_t vxv_69 = 0;
    while ((vxv_69 < 200000))
    {
        vxv_73 = velox_i64_add((int64_t)(vxv_73), (int64_t)(velox_i64_mod((int64_t)(velox_i64_mul((int64_t)(vxv_69), (int64_t)(vxv_69))), (int64_t)(13))));
        vxv_69 = velox_i64_add((int64_t)(vxv_69), (int64_t)(1));
    }
    return velox_i64_add((int64_t)(vxv_73), (int64_t)(vxv_78));
}
int main()
{
    int64_t vxv_6e = 8;
    int64_t vxv_73756d = 0;
    {
        int64_t velox_internal_loop_end_0 = vxv_6e;
        for (int64_t vxv_69 = 0; vxv_69 < velox_internal_loop_end_0; vxv_69++)
        {
            int64_t vxv_73 = vxv_73756d;
            vxv_73756d = velox_i64_add((int64_t)(vxv_73), (int64_t)(vxf_6865617679(vxv_69)));
            printf("%lld\n", (long long)(vxv_73756d));
        }
    }
    return 0;
}
