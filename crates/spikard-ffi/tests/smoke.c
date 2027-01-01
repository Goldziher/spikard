/*
 * Smoke test of the C ABI from C: build an application, register a handler for every method, serve
 * requests, check that each failure sets its error code, and count the released handler contexts.
 *
 * `python3 scripts/check_ffi.py smoke` compiles it against include/spikard.h and the built library.
 * A panic cannot be raised from C, because an `extern "C"` callback must not unwind. The unit tests of
 * the service glue in the spikard-ffi crate cover that failure.
 */

#define _POSIX_C_SOURCE 200809L
/* macOS hides INADDR_LOOPBACK from a program that asks for POSIX only. */
#define _DARWIN_C_SOURCE

#include "spikard.h"

#include <arpa/inet.h>
#include <netinet/in.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

typedef char *(*Handler)(void *, const char *);
typedef void (*ResponseFree)(char *);
typedef void (*ContextFree)(void *);
typedef int32_t (*Register)(SpikardHandle, Handler, ResponseFree, void *, ContextFree, const char *);

typedef struct {
    const char *path;
    Register add;
} Route;

/* The context of one registration. */
typedef struct {
    atomic_int calls;
    atomic_int running;
    atomic_int freed;
    atomic_int freed_while_running;
} Context;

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
    return spikard_last_error_code() == code && context != NULL && context[0] != '\0' &&
           strstr(context, text) != NULL;
}

static void pause_briefly(void) {
    const struct timespec interval = {0, 20 * 1000 * 1000};
    nanosleep(&interval, NULL);
}

static char *answer(void *data, const char *request) {
    static const char response[] = "{\"content\":\"answer\",\"status_code\":200,\"headers\":{}}";
    Context *context = data;
    char *copy = malloc(sizeof response);
    atomic_fetch_add(&context->running, 1);
    atomic_fetch_add(&context->calls, 1);
    if (copy != NULL && request != NULL) {
        memcpy(copy, response, sizeof response);
    }
    atomic_fetch_sub(&context->running, 1);
    return copy;
}

static char *refuse(void *data, const char *request) {
    Context *context = data;
    (void)request;
    atomic_fetch_add(&context->calls, 1);
    return NULL;
}

static void release(char *response) {
    free(response);
}

/* What a handler found in the `claims` member of its requests. */
typedef struct {
    atomic_int subject;
    atomic_int empty;
} SeenClaims;

static char *read_claims(void *data, const char *request) {
    static const char response[] = "{\"content\":\"answer\",\"status_code\":200,\"headers\":{}}";
    SeenClaims *seen = data;
    char *copy = malloc(sizeof response);
    if (strstr(request, "\"claims\":null") != NULL) {
        atomic_fetch_add(&seen->empty, 1);
    }
    if (strstr(request, "\"claims\":{") != NULL && strstr(request, "\"sub\":\"user123\"") != NULL) {
        atomic_fetch_add(&seen->subject, 1);
    }
    if (copy != NULL) {
        memcpy(copy, response, sizeof response);
    }
    return copy;
}

static void release_context(void *data) {
    Context *context = data;
    if (atomic_load(&context->running) != 0) {
        atomic_fetch_add(&context->freed_while_running, 1);
    }
    atomic_fetch_add(&context->freed, 1);
    /* A call of the library from here must neither deadlock nor replace the error of the caller. */
    spikard_app_free(UINT64_MAX);
}

static const Route routes[] = {
    {"/get", spikard_app_get},         {"/post", spikard_app_post},
    {"/put", spikard_app_put},         {"/patch", spikard_app_patch},
    {"/delete", spikard_app_delete},   {"/head", spikard_app_head},
    {"/options", spikard_app_options}, {"/connect", spikard_app_connect},
    {"/trace", spikard_app_trace},
};

enum { ROUTE_COUNT = sizeof routes / sizeof routes[0] };

/* How many contexts were released, or -1 when one was released twice or during a call. */
static int released(Context *contexts, size_t count) {
    int total = 0;
    size_t i;
    for (i = 0; i < count; i++) {
        int freed = atomic_load(&contexts[i].freed);
        if (freed > 1 || atomic_load(&contexts[i].freed_while_running) != 0) {
            return -1;
        }
        total += freed;
    }
    return total;
}

static void check_registration(void) {
    static Context contexts[ROUTE_COUNT + 1];
    Context *builder_context = &contexts[ROUTE_COUNT];
    SpikardHandle app = spikard_app_new();
    SpikardHandle config = spikard_server_config_default();
    SpikardHandle builder = spikard_route_builder_new(0, "/builder");
    size_t i;

    CHECK(app != 0);
    CHECK(config != 0);
    CHECK(builder != 0);

    /* The application copies both values, so they can be freed before it. */
    CHECK(spikard_app_config(app, config) == app);
    CHECK(spikard_app_register_route(app, answer, release, builder_context, release_context, builder) == 0);
    spikard_server_config_free(config);
    CHECK(spikard_last_error_code() == 0);
    spikard_route_builder_free(builder);
    CHECK(spikard_last_error_code() == 0);

    for (i = 0; i < ROUTE_COUNT; i++) {
        CHECK(routes[i].add(app, answer, release, &contexts[i], release_context, routes[i].path) == 0);
    }
    CHECK(spikard_app_get(app, answer, release, NULL, NULL, "/without-destructor") == 0);
    CHECK(released(contexts, ROUTE_COUNT + 1) == 0);

    spikard_app_free(app);
    CHECK(spikard_last_error_code() == 0);
    CHECK(released(contexts, ROUTE_COUNT + 1) == ROUTE_COUNT + 1);
}

/* How to make a registration fail. */
typedef enum {
    ZERO_OWNER,
    FREED_OWNER,
    NULL_PATH,
    INVALID_PATH,
    NULL_CALLBACK,
    NULL_RELEASE,
    INVALID_SCHEMA
} Fault;

typedef struct {
    Fault fault;
    int32_t code;
    const char *text;
} Failure;

static const Failure failure_table[] = {
    {ZERO_OWNER, SpikardErrorCodeInvalidHandle, "zero"},
    {FREED_OWNER, SpikardErrorCodeInvalidHandle, "handle"},
    {NULL_PATH, SpikardErrorCodeInvalidArgument, "'path'"},
    {INVALID_PATH, SpikardErrorCodeInvalidArgument, "UTF-8"},
    {NULL_CALLBACK, SpikardErrorCodeInvalidArgument, "'callback'"},
    {NULL_RELEASE, SpikardErrorCodeInvalidArgument, "'response_free'"},
    {INVALID_SCHEMA, SpikardAppErrorRoute, "chema"},
};

static int32_t register_with_schema(SpikardHandle app, const char *schema, Context *context) {
    SpikardHandle builder =
        spikard_route_builder_request_schema_json(spikard_route_builder_new(1, "/schema"), schema);
    int32_t code;
    CHECK(builder != 0);
    code = spikard_app_register_route(app, answer, release, context, release_context, builder);
    /* Freeing it after a failure would clear the error that the caller checks. */
    if (code == 0) {
        spikard_route_builder_free(builder);
    }
    return code;
}

static int32_t register_with(Fault fault, SpikardHandle app, SpikardHandle freed, Context *context) {
    switch (fault) {
    case ZERO_OWNER:
        return spikard_app_get(0, answer, release, context, release_context, "/fault");
    case FREED_OWNER:
        return spikard_app_get(freed, answer, release, context, release_context, "/fault");
    case NULL_PATH:
        return spikard_app_get(app, answer, release, context, release_context, NULL);
    case INVALID_PATH:
        return spikard_app_get(app, answer, release, context, release_context, "/\xff");
    case NULL_CALLBACK:
        return spikard_app_get(app, NULL, release, context, release_context, "/fault");
    case NULL_RELEASE:
        return spikard_app_get(app, answer, NULL, context, release_context, "/fault");
    case INVALID_SCHEMA:
        return register_with_schema(app, "{\"type\":12}", context);
    }
    return 0;
}

static void check_failures(void) {
    enum { FAILURE_COUNT = sizeof failure_table / sizeof failure_table[0] };
    static Context contexts[FAILURE_COUNT];
    static Context accepted;
    SpikardHandle app = spikard_app_new();
    SpikardHandle freed = spikard_app_new();
    size_t i;

    CHECK(app != 0);
    spikard_app_free(freed);
    for (i = 0; i < FAILURE_COUNT; i++) {
        const Failure *failure = &failure_table[i];
        int before = failures;

        CHECK(register_with(failure->fault, app, freed, &contexts[i]) == failure->code);
        CHECK(failed_with(failure->code, failure->text));
        CHECK(released(&contexts[i], 1) == 1);

        /* A rejected call leaves the application usable, and the next call clears its error. */
        CHECK(spikard_app_get(app, answer, release, NULL, NULL, "/after") == 0);
        CHECK(spikard_last_error_code() == 0);
        CHECK(spikard_last_error_context() == NULL);
        if (failures != before) {
            fprintf(stderr, "smoke.c: the failures above belong to the case \"%s\"\n", failure->text);
        }
    }

    /* The schema was the only fault of INVALID_SCHEMA. */
    CHECK(register_with_schema(app, "{\"type\":\"object\"}", &accepted) == 0);
    spikard_app_free(app);
    CHECK(spikard_last_error_code() == 0);
    CHECK(released(&accepted, 1) == 1);
}

static void check_rejected_arguments(void) {
    SpikardHandle app = spikard_app_new();
    size_t i;

    CHECK(app != 0);
    for (i = 0; i < ROUTE_COUNT; i++) {
        CHECK(routes[i].add(0, answer, release, NULL, NULL, routes[i].path) == SpikardErrorCodeInvalidHandle);
        CHECK(failed_with(SpikardErrorCodeInvalidHandle, "zero"));
        CHECK(routes[i].add(app, answer, release, NULL, NULL, NULL) == SpikardErrorCodeInvalidArgument);
        CHECK(failed_with(SpikardErrorCodeInvalidArgument, "'path'"));
    }
    CHECK(spikard_app_register_route(app, answer, release, NULL, NULL, 0) == SpikardErrorCodeInvalidHandle);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "zero"));
    CHECK(spikard_app_config(0, 0) == 0);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "zero"));
    CHECK(spikard_app_config(app, 0) == 0);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "zero"));
    CHECK(spikard_app_ep_run(0) == SpikardErrorCodeInvalidHandle);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "zero"));
    CHECK(spikard_route_builder_new(-1, "/unknown") == 0);
    CHECK(failed_with(SpikardErrorCodeInvalidArgument, "Method"));
    CHECK(spikard_server_config_from_json(NULL) == 0);
    CHECK(spikard_last_error_code() != 0);
    CHECK(spikard_server_config_from_json("{") == 0);
    CHECK(spikard_last_error_code() != 0);
    spikard_app_free(app);
    CHECK(spikard_last_error_code() == 0);
}

typedef struct {
    SpikardHandle app;
    int32_t status;
    atomic_int returned;
} Server;

static void *serve(void *data) {
    Server *server = data;
    server->status = spikard_app_ep_run(server->app);
    atomic_store(&server->returned, 1);
    return NULL;
}

/* A port that was free a moment ago, or 0. */
static uint16_t free_port(void) {
    struct sockaddr_in address = {0};
    socklen_t length = sizeof address;
    int listener = socket(AF_INET, SOCK_STREAM, 0);
    uint16_t port = 0;
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (listener < 0) {
        return 0;
    }
    if (bind(listener, (struct sockaddr *)&address, sizeof address) == 0 &&
        getsockname(listener, (struct sockaddr *)&address, &length) == 0) {
        port = ntohs(address.sin_port);
    }
    close(listener);
    return port;
}

/* The status of a GET request with the header lines `headers`, or 0 when the server does not answer. */
static int request_status_with(uint16_t port, const char *path, const char *headers) {
    struct sockaddr_in address = {0};
    char buffer[1024];
    size_t used = 0;
    int status = 0;
    int client = socket(AF_INET, SOCK_STREAM, 0);
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    address.sin_port = htons(port);
    if (client < 0) {
        return 0;
    }
    if (connect(client, (struct sockaddr *)&address, sizeof address) == 0) {
        int length = snprintf(buffer, sizeof buffer,
                              "GET %s HTTP/1.1\r\nHost: localhost\r\n%sConnection: close\r\n\r\n", path, headers);
        if (length > 0 && send(client, buffer, (size_t)length, 0) == length) {
            ssize_t received;
            while (used < sizeof buffer - 1 &&
                   (received = recv(client, buffer + used, sizeof buffer - 1 - used, 0)) > 0) {
                used += (size_t)received;
            }
            buffer[used] = '\0';
            if (sscanf(buffer, "HTTP/1.1 %d", &status) != 1) {
                status = 0;
            }
        }
    }
    close(client);
    return status;
}

static int request_status(uint16_t port, const char *path) {
    return request_status_with(port, path, "");
}

/* Every context is released exactly once, and only after the server has stopped. */
static void check_served_contexts(void) {
    enum { ANSWER, REFUSE, UNUSED, SERVED_COUNT };
    static Context contexts[SERVED_COUNT];
    static Server server;
    const int attempts = 500;
    uint16_t port = free_port();
    char config_text[32];
    SpikardHandle config;
    pthread_t thread;
    int started;
    int status = 0;
    int i;

    CHECK(port != 0);
    snprintf(config_text, sizeof config_text, "{\"port\":%u}", (unsigned)port);
    config = spikard_server_config_from_json(config_text);
    CHECK(config != 0);
    /* The server replaces this once it waits for the signal, so an early signal cannot end the test. */
    CHECK(signal(SIGTERM, SIG_IGN) != SIG_ERR);

    server.app = spikard_app_new();
    CHECK(server.app != 0);
    CHECK(spikard_app_config(server.app, config) == server.app);
    spikard_server_config_free(config);
    CHECK(spikard_app_get(server.app, answer, release, &contexts[ANSWER], release_context, "/answer") == 0);
    CHECK(spikard_app_get(server.app, refuse, release, &contexts[REFUSE], release_context, "/refuse") == 0);
    CHECK(spikard_app_post(server.app, answer, release, &contexts[UNUSED], release_context, "/unused") == 0);
    started = pthread_create(&thread, NULL, serve, &server) == 0;
    CHECK(started);
    if (!started) {
        return;
    }

    for (i = 0; i < attempts && status == 0 && !atomic_load(&server.returned); i++) {
        status = request_status(port, "/answer");
        if (status == 0) {
            pause_briefly();
        }
    }
    CHECK(status == 200);
    CHECK(request_status(port, "/refuse") == 500);
    CHECK(atomic_load(&contexts[ANSWER].calls) == 1);
    CHECK(atomic_load(&contexts[REFUSE].calls) == 1);
    CHECK(!atomic_load(&server.returned));
    CHECK(released(contexts, SERVED_COUNT) == 0);

    for (i = 0; i < attempts && !atomic_load(&server.returned); i++) {
        kill(getpid(), SIGTERM);
        pause_briefly();
    }
    CHECK(atomic_load(&server.returned));
    if (!atomic_load(&server.returned)) {
        return;
    }
    pthread_join(thread, NULL);
    CHECK(server.status == 0);

    /* The last connection task can hold the handlers for a moment after the server has returned. */
    for (i = 0; i < attempts && released(contexts, SERVED_COUNT) != SERVED_COUNT; i++) {
        pause_briefly();
    }
    CHECK(released(contexts, SERVED_COUNT) == SERVED_COUNT);
    spikard_app_free(server.app);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "handle"));
}

/* A server in the background: start it, read its address, stop it twice and free its handle. */
static void check_background_server(void) {
    static Context context;
    const int attempts = 500;
    int i;
    SpikardHandle app = spikard_app_new();
    SpikardHandle config = spikard_server_config_from_json("{\"port\":0}");
    SpikardHandle server;
    char address[64] = {0};
    uintptr_t needed = 0;
    const char *colon;

    CHECK(app != 0);
    CHECK(config != 0);
    CHECK(spikard_app_config(app, config) == app);
    spikard_server_config_free(config);
    CHECK(spikard_app_get(app, answer, release, &context, release_context, "/answer") == 0);
    server = spikard_app_start(app);
    CHECK(server != 0);
    if (server == 0) {
        return;
    }
    CHECK(spikard_server_local_addr(server, NULL, 0, &needed) == SpikardErrorCodeInvalidArgument);
    CHECK(needed > 0 && needed <= sizeof address);
    CHECK(spikard_server_local_addr(server, address, sizeof address, &needed) == 0);
    colon = strrchr(address, ':');
    CHECK(colon != NULL);
    if (colon != NULL) {
        CHECK(request_status((uint16_t)strtoul(colon + 1, NULL, 10), "/answer") == 200);
    }
    CHECK(spikard_server_wait(server, 1) == SpikardErrorCodeDrainTimeout);
    CHECK(failed_with(SpikardErrorCodeDrainTimeout, "timeout"));
    CHECK(spikard_server_stop(server, 0) == 0);
    CHECK(spikard_server_wait(server, UINT64_MAX) == 0);
    CHECK(spikard_server_stop(server, 0) == SpikardErrorCodeAlreadyStopped);
    CHECK(failed_with(SpikardErrorCodeAlreadyStopped, "stopped before"));
    for (i = 0; i < attempts && released(&context, 1) != 1; i++) {
        pause_briefly();
    }
    CHECK(released(&context, 1) == 1);
    spikard_server_free(server);
    CHECK(spikard_last_error_code() == 0);
    CHECK(spikard_server_stop(server, 0) == SpikardErrorCodeInvalidHandle);
}

/* A handler reads the claims of a verified token, and an empty value on a route without authentication. */
static void check_claims(void) {
    static SeenClaims secured;
    static SeenClaims anonymous;
    /* The claims of the token include "sub": "user123", and it expires in 2053. */
    static const char authorization[] =
        "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9."
        "eyJzdWIiOiJ1c2VyMTIzIiwiZXhwIjoyNjI2NzgzOTQ2LCJpYXQiOjE3NjI3ODM5NDYsImF1ZCI6WyJodHRwczovL2FwaS5leGFt"
        "cGxlLmNvbSJdLCJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20ifQ."
        "TpRpCJeXROQ12-ehRCVZm6EgN7Dn6QpfoekxJvnzgQg\r\n";
    SpikardHandle app = spikard_app_new();
    SpikardHandle config = spikard_server_config_from_json("{\"port\":0}");
    SpikardHandle jwt = spikard_jwt_config_from_json(
        "{\"key\":{\"type\":\"secret\",\"secret\":\"test-secret-key-do-not-use-in-production\"},"
        "\"audience\":[\"https://api.example.com\"],\"issuer\":\"https://auth.example.com\"}");
    SpikardHandle builder = spikard_route_builder_jwt_auth(spikard_route_builder_new(0, "/me"), jwt);
    SpikardHandle server;
    char address[64] = {0};
    uintptr_t needed = 0;
    const char *colon;

    CHECK(app != 0);
    CHECK(config != 0);
    CHECK(jwt != 0);
    CHECK(builder != 0);
    CHECK(spikard_app_config(app, config) == app);
    spikard_server_config_free(config);
    spikard_jwt_config_free(jwt);
    CHECK(spikard_app_register_route(app, read_claims, release, &secured, NULL, builder) == 0);
    spikard_route_builder_free(builder);
    CHECK(spikard_app_get(app, read_claims, release, &anonymous, NULL, "/open") == 0);
    server = spikard_app_start(app);
    CHECK(server != 0);
    if (server == 0) {
        return;
    }
    CHECK(spikard_server_local_addr(server, address, sizeof address, &needed) == 0);
    colon = strrchr(address, ':');
    CHECK(colon != NULL);
    if (colon != NULL) {
        uint16_t port = (uint16_t)strtoul(colon + 1, NULL, 10);
        CHECK(request_status_with(port, "/me", authorization) == 200);
        CHECK(request_status(port, "/open") == 200);
    }
    CHECK(atomic_load(&secured.subject) == 1);
    CHECK(atomic_load(&secured.empty) == 0);
    CHECK(atomic_load(&anonymous.empty) == 1);
    CHECK(atomic_load(&anonymous.subject) == 0);
    CHECK(spikard_server_stop(server, 0) == 0);
    spikard_server_free(server);
}

int main(void) {
    const char *version = spikard_version();
    char parts[64];

    CHECK(spikard_abi_version() == SPIKARD_ABI_VERSION);
    CHECK(version != NULL && strcmp(version, SPIKARD_VERSION) == 0);
    snprintf(parts, sizeof parts, "%d.%d.%d", SPIKARD_VERSION_MAJOR, SPIKARD_VERSION_MINOR, SPIKARD_VERSION_PATCH);
    CHECK(version != NULL && strncmp(version, parts, strlen(parts)) == 0);
    check_registration();
    check_failures();
    check_rejected_arguments();
    check_served_contexts();
    check_background_server();
    check_claims();

    printf("%d checks, %d failures\n", checks, failures);
    return failures == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
