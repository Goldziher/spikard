/*
 * Smoke test of the C ABI from C: build an application, register a handler for every method, serve
 * requests, check that each failure sets its error code, and count the released handler contexts.
 * The handlers answer through tokens, from the callback and from other threads, so the test also covers
 * binary bodies, cancellation, a second answer to a token and many requests that wait at once.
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
#include <sys/resource.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>
#ifdef __APPLE__
#include <mach/mach.h>
#endif

typedef void (*Handler)(void *, const SPIKARDRequestView *, uint64_t);
typedef void (*ContextFree)(void *);
typedef int32_t (*Register)(SpikardHandle, const char *, Handler, void *, ContextFree);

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

static SPIKARDSlice slice_of(const char *text) {
    SPIKARDSlice slice = {(const uint8_t *)text, strlen(text)};
    return slice;
}

/* Whether `slice`, which has no terminating NUL, contains `text`. */
static int contains(SPIKARDSlice slice, const char *text) {
    size_t length = strlen(text);
    size_t i;
    for (i = 0; i + length <= slice.len; i++) {
        if (memcmp(slice.data + i, text, length) == 0) {
            return 1;
        }
    }
    return 0;
}

enum { BODY_EMPTY = 0, BODY_JSON = 1, BODY_BYTES = 2, BODY_TEXT = 3 };

static int32_t reply(uint64_t token, int32_t status, int32_t kind, SPIKARDSlice body) {
    SPIKARDResponseView response = {0};
    response.struct_size = sizeof response;
    response.status = status;
    response.body_kind = kind;
    response.body = body;
    return spikard_respond(token, &response);
}

static void answer(void *data, const SPIKARDRequestView *request, uint64_t token) {
    Context *context = data;
    atomic_fetch_add(&context->running, 1);
    atomic_fetch_add(&context->calls, 1);
    if (request != NULL) {
        reply(token, 200, BODY_TEXT, slice_of("answer"));
    }
    atomic_fetch_sub(&context->running, 1);
}

static void refuse(void *data, const SPIKARDRequestView *request, uint64_t token) {
    Context *context = data;
    (void)request;
    atomic_fetch_add(&context->calls, 1);
    spikard_respond_error(token, slice_of("Refused"), slice_of("the handler refuses"));
}

/* What a handler found in the claims of its requests. */
typedef struct {
    atomic_int subject;
    atomic_int empty;
} SeenClaims;

static void read_claims(void *data, const SPIKARDRequestView *request, uint64_t token) {
    SeenClaims *seen = data;
    if (request->claims_json.len == 0) {
        atomic_fetch_add(&seen->empty, 1);
    }
    if (contains(request->claims_json, "\"sub\":\"user123\"")) {
        atomic_fetch_add(&seen->subject, 1);
    }
    reply(token, 200, BODY_EMPTY, slice_of(""));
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
    CHECK(spikard_app_register_route(app, builder, answer, builder_context, release_context) == 0);
    spikard_server_config_free(config);
    CHECK(spikard_last_error_code() == 0);
    spikard_route_builder_free(builder);
    CHECK(spikard_last_error_code() == 0);

    for (i = 0; i < ROUTE_COUNT; i++) {
        CHECK(routes[i].add(app, routes[i].path, answer, &contexts[i], release_context) == 0);
    }
    CHECK(spikard_app_get(app, "/without-destructor", answer, NULL, NULL) == 0);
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
    {INVALID_SCHEMA, SpikardAppErrorRoute, "chema"},
};

static int32_t register_with_schema(SpikardHandle app, const char *schema, Context *context) {
    SpikardHandle builder =
        spikard_route_builder_request_schema_json(spikard_route_builder_new(1, "/schema"), schema);
    int32_t code;
    CHECK(builder != 0);
    code = spikard_app_register_route(app, builder, answer, context, release_context);
    /* Freeing it after a failure would clear the error that the caller checks. */
    if (code == 0) {
        spikard_route_builder_free(builder);
    }
    return code;
}

static int32_t register_with(Fault fault, SpikardHandle app, SpikardHandle freed, Context *context) {
    switch (fault) {
    case ZERO_OWNER:
        return spikard_app_get(0, "/fault", answer, context, release_context);
    case FREED_OWNER:
        return spikard_app_get(freed, "/fault", answer, context, release_context);
    case NULL_PATH:
        return spikard_app_get(app, NULL, answer, context, release_context);
    case INVALID_PATH:
        return spikard_app_get(app, "/\xff", answer, context, release_context);
    case NULL_CALLBACK:
        return spikard_app_get(app, "/fault", NULL, context, release_context);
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
        CHECK(spikard_app_get(app, "/after", answer, NULL, NULL) == 0);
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
        CHECK(routes[i].add(0, routes[i].path, answer, NULL, NULL) == SpikardErrorCodeInvalidHandle);
        CHECK(failed_with(SpikardErrorCodeInvalidHandle, "zero"));
        CHECK(routes[i].add(app, NULL, answer, NULL, NULL) == SpikardErrorCodeInvalidArgument);
        CHECK(failed_with(SpikardErrorCodeInvalidArgument, "'path'"));
    }
    CHECK(spikard_app_register_route(app, 0, answer, NULL, NULL) == SpikardErrorCodeInvalidHandle);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "zero"));
    CHECK(spikard_app_config(0, 0) == 0);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "zero"));
    CHECK(spikard_app_config(app, 0) == 0);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "zero"));
    CHECK(spikard_respond(0, NULL) == SpikardErrorCodeInvalidHandle);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "token"));
    CHECK(spikard_request_is_cancelled(0) == 0);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "token"));
    CHECK(spikard_request_json(0) == NULL);
    CHECK(failed_with(SpikardErrorCodeInvalidHandle, "token"));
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
    CHECK(spikard_app_get(server.app, "/answer", answer, &contexts[ANSWER], release_context) == 0);
    CHECK(spikard_app_get(server.app, "/refuse", refuse, &contexts[REFUSE], release_context) == 0);
    CHECK(spikard_app_post(server.app, "/unused", answer, &contexts[UNUSED], release_context) == 0);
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
    CHECK(spikard_app_get(app, "/answer", answer, &context, release_context) == 0);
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
    CHECK(spikard_app_register_route(app, builder, read_claims, &secured, NULL) == 0);
    spikard_route_builder_free(builder);
    CHECK(spikard_app_get(app, "/open", read_claims, &anonymous, NULL) == 0);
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

/* A request that a handler hands to another thread. */
typedef struct {
    pthread_mutex_t lock;
    pthread_cond_t full;
    const SPIKARDRequestView *view;
    uint64_t token;
    pthread_t received_on;
    int32_t first;
    int32_t second;
    int32_t second_error;
    int other_thread;
    int headers_seen;
    int json_empty;
} Mailbox;

static Mailbox mailbox = {.lock = PTHREAD_MUTEX_INITIALIZER, .full = PTHREAD_COND_INITIALIZER};

static void post_to_mailbox(void *data, const SPIKARDRequestView *request, uint64_t token) {
    (void)data;
    pthread_mutex_lock(&mailbox.lock);
    mailbox.view = request;
    mailbox.token = token;
    mailbox.received_on = pthread_self();
    pthread_cond_signal(&mailbox.full);
    pthread_mutex_unlock(&mailbox.lock);
}

/* Answers the request of the mailbox with its own body, twice. */
static void *echo_from_another_thread(void *data) {
    const SPIKARDRequestView *view;
    uint64_t token;
    size_t i;
    (void)data;
    pthread_mutex_lock(&mailbox.lock);
    while (mailbox.view == NULL) {
        pthread_cond_wait(&mailbox.full, &mailbox.lock);
    }
    view = mailbox.view;
    token = mailbox.token;
    mailbox.other_thread = !pthread_equal(pthread_self(), mailbox.received_on);
    pthread_mutex_unlock(&mailbox.lock);
    for (i = 0; i < view->headers_len; i++) {
        if (contains(view->headers[i].name, "content-type")) {
            mailbox.headers_seen = 1;
        }
    }
    mailbox.json_empty = view->body_json.len == 0;
    mailbox.first = reply(token, 200, BODY_BYTES, view->body);
    mailbox.second = reply(token, 200, BODY_EMPTY, slice_of(""));
    mailbox.second_error = spikard_respond_error(token, slice_of("Again"), slice_of("twice"));
    return NULL;
}

enum { SLOW_REQUESTS = 1000 };

static atomic_uint_fast64_t waiting_token;
static atomic_int cancel_calls;
static atomic_uint_fast64_t slow_tokens[SLOW_REQUESTS];
static atomic_int slow_reserved;
/* Counts a request after its token is stored. */
static atomic_int slow_count;

static void count_cancel(void *data) {
    atomic_fetch_add((atomic_int *)data, 1);
}

static void wait_forever(void *data, const SPIKARDRequestView *request, uint64_t token) {
    (void)data;
    (void)request;
    spikard_request_on_cancel(token, count_cancel, &cancel_calls);
    atomic_store(&waiting_token, token);
}

static void keep_token(void *data, const SPIKARDRequestView *request, uint64_t token) {
    int index;
    (void)data;
    (void)request;
    index = atomic_fetch_add(&slow_reserved, 1);
    if (index < SLOW_REQUESTS) {
        atomic_store(&slow_tokens[index], token);
    }
    atomic_fetch_add(&slow_count, 1);
}

/* The number of threads of this process, or -1. */
static int thread_count(void) {
#ifdef __APPLE__
    thread_act_array_t threads;
    mach_msg_type_number_t count = 0;
    mach_msg_type_number_t i;
    if (task_threads(mach_task_self(), &threads, &count) != KERN_SUCCESS) {
        return -1;
    }
    for (i = 0; i < count; i++) {
        mach_port_deallocate(mach_task_self(), threads[i]);
    }
    vm_deallocate(mach_task_self(), (vm_address_t)threads, count * sizeof *threads);
    return (int)count;
#else
    FILE *file = fopen("/proc/self/status", "r");
    char line[128];
    int count = -1;
    if (file == NULL) {
        return -1;
    }
    while (fgets(line, sizeof line, file) != NULL) {
        if (sscanf(line, "Threads: %d", &count) == 1) {
            break;
        }
    }
    fclose(file);
    return count;
#endif
}

/* A connection to the server that has sent `length` bytes of `request`, or -1. */
static int send_to(uint16_t port, const void *request, size_t length) {
    struct sockaddr_in address = {0};
    int client = socket(AF_INET, SOCK_STREAM, 0);
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    address.sin_port = htons(port);
    if (client < 0) {
        return -1;
    }
    if (connect(client, (struct sockaddr *)&address, sizeof address) != 0 ||
        send(client, request, length, 0) != (ssize_t)length) {
        close(client);
        return -1;
    }
    return client;
}

/* Read until the server closes the connection, and return the number of bytes. */
static size_t read_all(int client, char *buffer, size_t capacity) {
    size_t used = 0;
    ssize_t received;
    while (used < capacity - 1 && (received = recv(client, buffer + used, capacity - 1 - used, 0)) > 0) {
        used += (size_t)received;
    }
    buffer[used] = '\0';
    return used;
}

/* A body with NUL bytes and invalid UTF-8 arrives, and returns from another thread, unchanged. */
static void check_echo(uint16_t port) {
    static const unsigned char body[] = {0, 0xff, 'a', 0, 0xc3, 0x28};
    static const char head[] = "POST /echo HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n"
                               "Content-Type: application/octet-stream\r\nContent-Length: 6\r\n\r\n";
    unsigned char request[sizeof head - 1 + sizeof body];
    char response[1024];
    const char *found = NULL;
    size_t used;
    size_t i;
    pthread_t thread;
    int client;
    int started = pthread_create(&thread, NULL, echo_from_another_thread, NULL) == 0;

    CHECK(started);
    if (!started) {
        return;
    }
    memcpy(request, head, sizeof head - 1);
    memcpy(request + sizeof head - 1, body, sizeof body);
    client = send_to(port, request, sizeof request);
    CHECK(client >= 0);
    if (client < 0) {
        return;
    }
    used = read_all(client, response, sizeof response);
    close(client);
    pthread_join(thread, NULL);
    for (i = 0; i + 4 <= used && found == NULL; i++) {
        if (memcmp(response + i, "\r\n\r\n", 4) == 0) {
            found = response + i + 4;
        }
    }
    CHECK(found != NULL && (size_t)(response + used - found) == sizeof body &&
          memcmp(found, body, sizeof body) == 0);
    CHECK(mailbox.other_thread);
    CHECK(mailbox.headers_seen);
    CHECK(mailbox.json_empty);
    CHECK(mailbox.first == 0);
    CHECK(mailbox.second == SpikardErrorCodeInvalidHandle);
    CHECK(mailbox.second_error == SpikardErrorCodeInvalidHandle);
}

/* The token of a request is cancelled when the client disconnects, before anything answers it. */
static void check_disconnect(uint16_t port) {
    static const char request[] = "GET /wait HTTP/1.1\r\nHost: localhost\r\n\r\n";
    const int attempts = 500;
    uint64_t token;
    int client = send_to(port, request, sizeof request - 1);
    int i;

    CHECK(client >= 0);
    if (client < 0) {
        return;
    }
    for (i = 0; i < attempts && atomic_load(&waiting_token) == 0; i++) {
        pause_briefly();
    }
    token = atomic_load(&waiting_token);
    CHECK(token != 0);
    CHECK(spikard_request_is_cancelled(token) == 0);
    CHECK(spikard_last_error_code() == 0);
    close(client);
    for (i = 0; i < attempts && spikard_request_is_cancelled(token) == 0; i++) {
        pause_briefly();
    }
    CHECK(spikard_request_is_cancelled(token) == 1);
    /* The library marks the token as cancelled before it calls the callback. */
    for (i = 0; i < attempts && atomic_load(&cancel_calls) == 0; i++) {
        pause_briefly();
    }
    CHECK(atomic_load(&cancel_calls) == 1);
    CHECK(reply(token, 200, BODY_EMPTY, slice_of("")) == 0);
    CHECK(reply(token, 200, BODY_EMPTY, slice_of("")) == SpikardErrorCodeInvalidHandle);
}

/* Requests that wait for their answer hold no thread. */
static void check_slow_requests(uint16_t port) {
    static const char request[] = "GET /slow HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    static int clients[SLOW_REQUESTS];
    const int attempts = 1500;
    char response[512];
    int before = thread_count();
    int after;
    int answered = 0;
    int successes = 0;
    int connected = 0;
    int i;

    CHECK(before > 0);
    for (i = 0; i < SLOW_REQUESTS; i++) {
        clients[i] = send_to(port, request, sizeof request - 1);
        connected += clients[i] >= 0;
    }
    CHECK(connected == SLOW_REQUESTS);
    for (i = 0; i < attempts && atomic_load(&slow_count) < connected; i++) {
        pause_briefly();
    }
    CHECK(atomic_load(&slow_count) == SLOW_REQUESTS);
    after = thread_count();
    CHECK(after > 0 && after - before < 100);
    /* After a timeout the filled slots need not be the first ones, so look at each. An empty slot is 0. */
    for (i = 0; i < SLOW_REQUESTS; i++) {
        uint64_t token = atomic_load(&slow_tokens[i]);
        if (token != 0) {
            answered += reply(token, 200, BODY_TEXT, slice_of("late")) == 0;
        }
    }
    CHECK(answered == SLOW_REQUESTS);
    for (i = 0; i < SLOW_REQUESTS; i++) {
        int status = 0;
        if (clients[i] < 0) {
            continue;
        }
        read_all(clients[i], response, sizeof response);
        successes += sscanf(response, "HTTP/1.1 %d", &status) == 1 && status == 200;
        close(clients[i]);
    }
    CHECK(successes == SLOW_REQUESTS);
}

static void check_asynchronous_answers(void) {
    static Context context;
    struct rlimit limit;
    SpikardHandle app = spikard_app_new();
    SpikardHandle config = spikard_server_config_from_json("{\"port\":0}");
    SpikardHandle server;
    char address[64] = {0};
    uintptr_t needed = 0;
    const char *colon;
    const int attempts = 500;
    int i;

    /* Each slow request takes a socket here and one in the server. */
    CHECK(getrlimit(RLIMIT_NOFILE, &limit) == 0);
    const rlim_t wanted = 4 * SLOW_REQUESTS;
    if (limit.rlim_cur < wanted) {
        limit.rlim_cur = limit.rlim_max < wanted ? limit.rlim_max : wanted;
        CHECK(setrlimit(RLIMIT_NOFILE, &limit) == 0);
    }
    CHECK(app != 0);
    CHECK(config != 0);
    CHECK(spikard_app_config(app, config) == app);
    spikard_server_config_free(config);
    CHECK(spikard_app_post(app, "/echo", post_to_mailbox, NULL, NULL) == 0);
    CHECK(spikard_app_get(app, "/wait", wait_forever, NULL, NULL) == 0);
    CHECK(spikard_app_get(app, "/slow", keep_token, &context, release_context) == 0);
    CHECK(spikard_app_get(app, "/answer", answer, &context, NULL) == 0);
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
        CHECK(request_status(port, "/answer") == 200);
        check_echo(port);
        check_disconnect(port);
        check_slow_requests(port);
    }
    CHECK(spikard_server_stop(server, 0) == 0);
    for (i = 0; i < attempts && released(&context, 1) != 1; i++) {
        pause_briefly();
    }
    CHECK(released(&context, 1) == 1);
    spikard_server_free(server);
}

int main(void) {
    const char *version = spikard_version();
    char parts[64];

    CHECK(spikard_abi_version() == SPIKARD_ABI_VERSION);
    CHECK(version != NULL && strcmp(version, SPIKARD_VERSION) == 0);
    CHECK(signal(SIGPIPE, SIG_IGN) != SIG_ERR);
    snprintf(parts, sizeof parts, "%d.%d.%d", SPIKARD_VERSION_MAJOR, SPIKARD_VERSION_MINOR, SPIKARD_VERSION_PATCH);
    CHECK(version != NULL && strncmp(version, parts, strlen(parts)) == 0);
    check_registration();
    check_failures();
    check_rejected_arguments();
    check_served_contexts();
    check_background_server();
    check_claims();
    check_asynchronous_answers();

    printf("%d checks, %d failures\n", checks, failures);
    return failures == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
