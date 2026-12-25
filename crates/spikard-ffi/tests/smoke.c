/*
 * Smoke test of the C ABI from C: build an application, register a handler for every method, check
 * that rejected arguments set the last error, and free everything.
 *
 * `python3 scripts/check_ffi.py smoke` compiles it against include/spikard.h and the built library.
 */

#include "spikard.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef char *(*Handler)(void *, const char *);
typedef void (*ResponseFree)(char *);
typedef int32_t (*Register)(SPIKARDAlefHandle, Handler, ResponseFree, void *, const char *);

typedef struct {
    const char *path;
    Register add;
} Route;

static int checks = 0;
static int failures = 0;

static void check(int passed, int line, const char *text) {
    checks++;
    if (!passed) {
        const char *context = spikard_last_error_context();
        failures++;
        fprintf(stderr, "smoke.c:%d: failed: %s (last error %d: %s)\n", line, text,
                (int)spikard_last_error_code(), context != NULL ? context : "none");
    }
}

#define CHECK(condition) check((condition) != 0, __LINE__, #condition)

/* Whether the last call reported `code` with a message that contains `text`. */
static int failed_with(int32_t code, const char *text) {
    const char *context = spikard_last_error_context();
    return spikard_last_error_code() == code && context != NULL && strstr(context, text) != NULL;
}

static char *answer(void *context, const char *request) {
    static const char response[] = "{\"status_code\":200}";
    char *copy = malloc(sizeof response);
    (void)context;
    (void)request;
    if (copy != NULL) {
        memcpy(copy, response, sizeof response);
    }
    return copy;
}

static void release(char *response) {
    free(response);
}

static const Route routes[] = {
    {"/get", spikard_app_get},         {"/post", spikard_app_post},
    {"/put", spikard_app_put},         {"/patch", spikard_app_patch},
    {"/delete", spikard_app_delete},   {"/head", spikard_app_head},
    {"/options", spikard_app_options}, {"/connect", spikard_app_connect},
    {"/trace", spikard_app_trace},
};

static const size_t route_count = sizeof routes / sizeof routes[0];

static void check_registration(void) {
    SPIKARDAlefHandle app = spikard_app_new();
    SPIKARDAlefHandle config = spikard_server_config_default();
    SPIKARDAlefHandle builder = spikard_route_builder_new(0, "/builder");
    size_t i;

    CHECK(app != 0);
    CHECK(config != 0);
    CHECK(builder != 0);

    /* The application copies both values, so they can be freed before it. */
    CHECK(spikard_app_config(app, config) == app);
    CHECK(spikard_app_register_route(app, answer, release, NULL, builder) == 0);
    spikard_server_config_free(config);
    CHECK(spikard_last_error_code() == 0);
    spikard_route_builder_free(builder);
    CHECK(spikard_last_error_code() == 0);

    for (i = 0; i < route_count; i++) {
        CHECK(routes[i].add(app, answer, release, NULL, routes[i].path) == 0);
    }

    spikard_app_free(app);
    CHECK(spikard_last_error_code() == 0);
    CHECK(spikard_app_get(app, answer, release, NULL, "/freed") != 0);
    CHECK(failed_with(SpikardAlefInvalidHandle, "handle"));
}

static void check_rejected_arguments(void) {
    SPIKARDAlefHandle app = spikard_app_new();
    size_t i;

    CHECK(app != 0);
    for (i = 0; i < route_count; i++) {
        CHECK(routes[i].add(0, answer, release, NULL, routes[i].path) != 0);
        CHECK(failed_with(SpikardAlefInvalidHandle, "zero"));
        CHECK(routes[i].add(app, answer, release, NULL, NULL) != 0);
        CHECK(failed_with(SpikardAlefConversion, "'path'"));
    }

    CHECK(spikard_app_register_route(0, answer, release, NULL, 0) != 0);
    CHECK(failed_with(SpikardAlefInvalidHandle, "zero"));
    CHECK(spikard_app_register_route(app, answer, release, NULL, 0) != 0);
    CHECK(failed_with(SpikardAlefInvalidHandle, "zero"));
    CHECK(spikard_app_config(0, 0) == 0);
    CHECK(failed_with(SpikardAlefInvalidHandle, "zero"));
    CHECK(spikard_app_config(app, 0) == 0);
    CHECK(failed_with(SpikardAlefInvalidHandle, "zero"));
    CHECK(spikard_app_ep_run(0) != 0);
    CHECK(failed_with(SpikardAlefInvalidHandle, "zero"));
    CHECK(spikard_route_builder_new(-1, "/unknown") == 0);
    CHECK(failed_with(SpikardAlefConversion, "Method"));
    CHECK(spikard_server_config_from_json(NULL) == 0);
    CHECK(spikard_last_error_code() != 0);
    CHECK(spikard_server_config_from_json("{") == 0);
    CHECK(spikard_last_error_code() != 0);

    /* A rejected call leaves the application usable and the next call clears its error. */
    CHECK(spikard_app_get(app, answer, release, NULL, "/after") == 0);
    CHECK(spikard_last_error_code() == 0);
    CHECK(spikard_last_error_context() == NULL);
    spikard_app_free(app);
    CHECK(spikard_last_error_code() == 0);
}

int main(void) {
    const char *version = spikard_version();

    CHECK(version != NULL && version[0] != '\0');
    check_registration();
    check_rejected_arguments();

    printf("%d checks, %d failures\n", checks, failures);
    return failures == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
