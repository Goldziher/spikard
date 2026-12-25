/* Create, use and free C ABI objects from C, for AddressSanitizer and LeakSanitizer.
 *
 * Built and run by `scripts/ci/python/sanitize_ffi.py c-abi`. Prints the number of checks and exits
 * 1 when one fails.
 *
 * With an argument it plants one defect instead, to show that the sanitizers report it. The
 * argument `leak` skips spikard_free_string. The argument `use-after-free` reads a string after
 * spikard_free_string.
 */
#include "spikard.h"

#include <stdio.h>
#include <string.h>

#define ROUNDS 64

static const char CORS[] =
    "{\"allowed_origins\":[\"https://example.com\"],\"allowed_methods\":[\"GET\"]}";
static const char UPLOAD[] = "{\"filename\":\"a.txt\",\"content\":\"hello\"}";

static int checks;
static int failures;

static void check(bool ok, const char *what, int line) {
    checks++;
    if (!ok) {
        const char *context = spikard_last_error_context();
        failures++;
        fprintf(stderr, "ownership.c:%d: %s (last error %d: %s)\n", line, what,
                spikard_last_error_code(), context ? context : "none");
    }
}

#define CHECK(condition) check((condition), #condition, __LINE__)

/* The last call failed, with a code and a message. */
static bool failed(void) {
    const char *context = spikard_last_error_context();
    return spikard_last_error_code() != 0 && context != NULL && context[0] != '\0';
}

static bool invalid_handle(void) {
    return failed() && spikard_last_error_code() == SpikardAlefInvalidHandle;
}

static void check_strings(void) {
    SPIKARDAlefHandle cors = spikard_cors_config_from_json(CORS);
    CHECK(cors != 0);
    char *json = spikard_cors_config_to_json(cors);
    spikard_cors_config_free(cors);
    CHECK(spikard_last_error_code() == 0);
    /* The string belongs to the caller, so it outlives the handle. */
    CHECK(json != NULL && strstr(json, "https://example.com") != NULL);
    spikard_free_string(json);
    spikard_free_string(NULL);
}

static void check_bytes(void) {
    SPIKARDAlefHandle upload = spikard_upload_file_from_json(UPLOAD);
    uint8_t *bytes = NULL;
    uintptr_t length = 0;
    uintptr_t capacity = 0;
    CHECK(upload != 0);
    const uint8_t *borrowed = spikard_upload_file_content(upload, &length);
    CHECK(borrowed != NULL && length == 5 && memcmp(borrowed, "hello", 5) == 0);
    CHECK(spikard_upload_file_as_bytes(upload, &bytes, &length, &capacity) == 0);
    spikard_upload_file_free(upload);
    CHECK(bytes != NULL && length == 5 && memcmp(bytes, "hello", 5) == 0);
    /* Refused, so the buffer must survive until the matching call. */
    spikard_free_bytes(bytes, length, capacity + 1);
    CHECK(failed());
    CHECK(bytes[0] == 'h');
    spikard_free_bytes(bytes, length, capacity);
    CHECK(spikard_last_error_code() == 0);
}

static void check_bad_handles(void) {
    SPIKARDAlefHandle cors = spikard_cors_config_from_json(CORS);
    CHECK(cors != 0);

    CHECK(spikard_cors_config_to_json(0) == NULL);
    CHECK(invalid_handle());
    CHECK(spikard_cors_config_to_json(UINT64_MAX) == NULL);
    CHECK(invalid_handle());

    CHECK(spikard_upload_file_to_json(cors) == NULL);
    CHECK(invalid_handle());
    spikard_upload_file_free(cors);
    CHECK(invalid_handle());

    spikard_cors_config_free(cors);
    CHECK(spikard_last_error_code() == 0);
    CHECK(spikard_cors_config_to_json(cors) == NULL);
    CHECK(invalid_handle());
    spikard_cors_config_free(cors);
    CHECK(invalid_handle());
}

static void check_bad_input(void) {
    CHECK(spikard_cors_config_from_json(NULL) == 0);
    CHECK(failed());
    CHECK(spikard_cors_config_from_json("\"\xff\"") == 0);
    CHECK(failed());
    CHECK(spikard_cors_config_from_json("{") == 0);
    CHECK(failed());
}

static void check_app(void) {
    SPIKARDAlefHandle app = spikard_app_new();
    CHECK(app != 0);
    spikard_app_free(app);
    spikard_app_free(app);
    CHECK(invalid_handle());
}

/* Drops the pointers in its own frame, so no live register or stack slot keeps the strings
 * reachable. */
static __attribute__((noinline)) void plant_leak(void) {
    SPIKARDAlefHandle cors = spikard_cors_config_from_json(CORS);
    for (int i = 0; i < ROUNDS; i++) {
        volatile char first = spikard_cors_config_to_json(cors)[0];
        (void)first;
    }
    spikard_cors_config_free(cors);
}

static int plant_use_after_free(void) {
    SPIKARDAlefHandle cors = spikard_cors_config_from_json(CORS);
    char *json = spikard_cors_config_to_json(cors);
    spikard_cors_config_free(cors);
    spikard_free_string(json);
    return json[0] == '{' ? 0 : 2;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "leak") == 0) {
        plant_leak();
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "use-after-free") == 0) {
        return plant_use_after_free();
    }
    if (argc != 1) {
        fprintf(stderr, "usage: %s [leak | use-after-free]\n", argv[0]);
        return 2;
    }

    for (int round = 0; round < ROUNDS; round++) {
        check_strings();
        check_bytes();
        check_bad_handles();
        check_bad_input();
        check_app();
    }
    printf("checks: %d, failures: %d\n", checks, failures);
    return failures == 0 ? 0 : 1;
}
