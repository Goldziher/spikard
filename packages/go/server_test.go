//go:build spikard_server_abi

package spikard

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"runtime"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

const (
	testTimeout = 10 * time.Second
	localhost   = "127.0.0.1"
)

func respondWith(content string) Handler {
	return func(context.Context, *Request) (*Response, error) {
		return JSON(http.StatusOK, content)
	}
}

func newTestApp(t *testing.T, port uint16) *App {
	t.Helper()
	app, err := NewApp()
	if err != nil {
		t.Fatalf("NewApp: %v", err)
	}
	t.Cleanup(app.Close)
	host := localhost
	if err := app.Config(&ServerConfig{Host: &host, Port: &port}); err != nil {
		t.Fatalf("Config: %v", err)
	}
	return app
}

func startTestServer(t *testing.T, app *App) *Server {
	t.Helper()
	server, err := app.Start(t.Context())
	if err != nil {
		t.Fatalf("Start: %v", err)
	}
	return server
}

func shutDown(t *testing.T, server *Server) error {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
	defer cancel()
	return server.Shutdown(ctx)
}

func get(url string) (int, string, error) {
	client := http.Client{Timeout: testTimeout}
	response, err := client.Get(url)
	if err != nil {
		return 0, "", err
	}
	defer response.Body.Close()
	body, err := io.ReadAll(response.Body)
	return response.StatusCode, string(body), err
}

func freePort(t *testing.T) uint16 {
	t.Helper()
	listener, err := net.Listen("tcp", net.JoinHostPort(localhost, "0"))
	if err != nil {
		t.Fatalf("listen: %v", err)
	}
	defer listener.Close()
	return portOf(t, listener.Addr())
}

func portOf(t *testing.T, addr net.Addr) uint16 {
	t.Helper()
	tcp, ok := addr.(*net.TCPAddr)
	if !ok {
		t.Fatalf("address %v is a %T, want *net.TCPAddr", addr, addr)
	}
	return uint16(tcp.Port)
}

func TestShutdownReturnsAfterServingOnAFreePort(t *testing.T) {
	app := newTestApp(t, 0)
	if err := app.Get("/hello", respondWith("hello")); err != nil {
		t.Fatalf("Get: %v", err)
	}
	server := startTestServer(t, app)
	if port := portOf(t, server.Addr()); port == 0 {
		t.Error("Addr returns port 0, want the port the server is bound to")
	}

	status, body, err := get(fmt.Sprintf("http://%s/hello", server.Addr()))
	if err != nil {
		t.Fatalf("GET /hello: %v", err)
	}
	if status != http.StatusOK || !strings.Contains(body, "hello") {
		t.Errorf("GET /hello answers %d %q, want 200 with hello", status, body)
	}

	if err := shutDown(t, server); err != nil {
		t.Fatalf("Shutdown: %v", err)
	}
	if connection, err := net.DialTimeout("tcp", server.Addr().String(), time.Second); err == nil {
		connection.Close()
		t.Error("the server accepts connections after Shutdown")
	}
	if err := shutDown(t, server); err != nil {
		t.Errorf("a second Shutdown returns %v, want nil", err)
	}
}

func TestStartReturnsTheBindError(t *testing.T) {
	listener, err := net.Listen("tcp", net.JoinHostPort(localhost, "0"))
	if err != nil {
		t.Fatalf("listen: %v", err)
	}
	defer listener.Close()

	app := newTestApp(t, portOf(t, listener.Addr()))
	server, err := app.Start(t.Context())
	if err == nil {
		addr := server.Addr()
		t.Fatalf("Start on a taken port binds %v, Shutdown returns %v", addr, shutDown(t, server))
	}
	if !strings.Contains(strings.ToLower(err.Error()), "in use") &&
		!strings.Contains(err.Error(), "Only one usage of each socket address") {
		t.Errorf("Start returns %q, want the bind error of the operating system", err)
	}
}

func TestStartedAppIsClosed(t *testing.T) {
	app := newTestApp(t, 0)
	server := startTestServer(t, app)
	defer func() {
		if err := shutDown(t, server); err != nil {
			t.Errorf("Shutdown: %v", err)
		}
	}()

	if err := app.Get("/late", respondWith("late")); !errors.Is(err, ErrAppClosed) {
		t.Errorf("Get after Start returns %v, want ErrAppClosed", err)
	}
	if _, err := app.Start(t.Context()); !errors.Is(err, ErrAppClosed) {
		t.Errorf("a second Start returns %v, want ErrAppClosed", err)
	}
	app.Close()
}

func TestStartWithACancelledContext(t *testing.T) {
	app := newTestApp(t, 0)
	ctx, cancel := context.WithCancel(t.Context())
	cancel()
	if _, err := app.Start(ctx); !errors.Is(err, context.Canceled) {
		t.Fatalf("Start returns %v, want context.Canceled", err)
	}
	server := startTestServer(t, app)
	if err := shutDown(t, server); err != nil {
		t.Errorf("Shutdown: %v", err)
	}
}

func TestShutdownWaitsForTheRequestInFlight(t *testing.T) {
	app := newTestApp(t, 0)
	entered, release := make(chan struct{}), make(chan struct{})
	if err := app.Get("/slow", func(ctx context.Context, req *Request) (*Response, error) {
		close(entered)
		<-release
		return respondWith("finished")(ctx, req)
	}); err != nil {
		t.Fatalf("Get: %v", err)
	}
	server := startTestServer(t, app)

	type answer struct {
		body string
		err  error
	}
	answers := make(chan answer, 1)
	go func() {
		_, body, err := get(fmt.Sprintf("http://%s/slow", server.Addr()))
		answers <- answer{body, err}
	}()
	<-entered

	shutdown := make(chan error, 1)
	go func() { shutdown <- shutDown(t, server) }()
	select {
	case err := <-shutdown:
		t.Fatalf("Shutdown returns %v while a request is in flight", err)
	case <-time.After(200 * time.Millisecond):
	}
	close(release)

	if got := <-answers; got.err != nil || !strings.Contains(got.body, "finished") {
		t.Errorf("the request in flight ends with %q, %v", got.body, got.err)
	}
	if err := <-shutdown; err != nil {
		t.Errorf("Shutdown: %v", err)
	}
}

func TestShutdownEndsAtTheDeadline(t *testing.T) {
	app := newTestApp(t, 0)
	entered, release := make(chan struct{}), make(chan struct{})
	if err := app.Get("/stuck", func(ctx context.Context, req *Request) (*Response, error) {
		close(entered)
		<-release
		return respondWith("late")(ctx, req)
	}); err != nil {
		t.Fatalf("Get: %v", err)
	}
	server := startTestServer(t, app)
	requested := make(chan struct{})
	go func() {
		defer close(requested)
		// The server drops this request, so its outcome does not matter.
		_, _, _ = get(fmt.Sprintf("http://%s/stuck", server.Addr()))
	}()
	<-entered

	ctx, cancel := context.WithTimeout(t.Context(), 200*time.Millisecond)
	defer cancel()
	started := time.Now()
	if err := server.Shutdown(ctx); !errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("Shutdown returns %v, want context.DeadlineExceeded", err)
	}
	if elapsed := time.Since(started); elapsed > testTimeout/2 {
		t.Errorf("Shutdown takes %v with a deadline of 200ms", elapsed)
	}
	close(release)
	<-requested
}

func TestRunEndsWhenTheContextIsCancelled(t *testing.T) {
	port := freePort(t)
	app := newTestApp(t, port)
	if err := app.Get("/", respondWith("running")); err != nil {
		t.Fatalf("Get: %v", err)
	}
	ctx, cancel := context.WithCancel(t.Context())
	defer cancel()
	ended := make(chan error, 1)
	go func() { ended <- app.Run(ctx) }()

	url := "http://" + net.JoinHostPort(localhost, strconv.Itoa(int(port)))
	for deadline := time.Now().Add(testTimeout); ; time.Sleep(20 * time.Millisecond) {
		if _, _, err := get(url); err == nil {
			break
		}
		select {
		case err := <-ended:
			t.Fatalf("Run ends with %v before the context is cancelled", err)
		default:
		}
		if time.Now().After(deadline) {
			t.Fatal("the server does not answer")
		}
	}

	cancel()
	select {
	case err := <-ended:
		if err != nil {
			t.Errorf("Run returns %v after a cancellation, want nil", err)
		}
	case <-time.After(testTimeout):
		t.Fatal("Run does not return after its context is cancelled")
	}
}

func TestRunReturnsTheBindError(t *testing.T) {
	listener, err := net.Listen("tcp", net.JoinHostPort(localhost, "0"))
	if err != nil {
		t.Fatalf("listen: %v", err)
	}
	defer listener.Close()
	app := newTestApp(t, portOf(t, listener.Addr()))
	ctx, cancel := context.WithTimeout(t.Context(), testTimeout)
	defer cancel()
	if err := app.Run(ctx); err == nil || ctx.Err() != nil {
		t.Errorf("Run on a taken port returns %v, want the bind error at once", err)
	}
}

func TestFailedRegistrationReturnsAnError(t *testing.T) {
	app := newTestApp(t, 0)
	if err := app.Get("/", nil); err == nil {
		t.Error("Get accepts a nil handler")
	}
	if err := app.RegisterRoute(nil, respondWith("")); err == nil {
		t.Error("RegisterRoute accepts a nil builder")
	}
	builder, err := RouteBuilderNew(MethodGet, "/")
	if err != nil {
		t.Fatalf("RouteBuilderNew: %v", err)
	}
	builder.Free()
	if err := app.RegisterRoute(builder, respondWith("")); err == nil {
		t.Error("RegisterRoute accepts a freed builder")
	}
}

func TestRejectedRegistrationReportsTheLastErrorAndReleasesTheHandler(t *testing.T) {
	var live atomic.Int64
	app := newTestApp(t, 0)
	builder, err := RouteBuilderNew(MethodPost, "/items")
	if err != nil {
		t.Fatalf("RouteBuilderNew: %v", err)
	}
	defer builder.Free()

	err = app.RegisterRoute(builder.RequestSchemaJSON(json.RawMessage(`{"type":12}`)), trackedHandler(&live))
	if err == nil {
		t.Fatal("RegisterRoute accepts an invalid schema")
	}
	if !errors.Is(err, ErrRoute) {
		t.Errorf("%v is not ErrRoute", err)
	}
	if !strings.Contains(err.Error(), "chema") {
		t.Errorf("%q does not hold the last error of the library", err)
	}
	waitForRelease(t, &live)
}

// trackedHandler returns a handler that counts down live when the garbage collector finds it
// unreachable, which it can be only after its cgo.Handle is deleted.
func trackedHandler(live *atomic.Int64) Handler {
	marker := new([16]byte)
	live.Add(1)
	runtime.AddCleanup(marker, func(count *atomic.Int64) { count.Add(-1) }, live)
	return func(context.Context, *Request) (*Response, error) { return nil, errors.New(string(marker[:])) }
}

func waitForRelease(t *testing.T, live *atomic.Int64) {
	t.Helper()
	for deadline := time.Now().Add(testTimeout); live.Load() != 0; time.Sleep(10 * time.Millisecond) {
		if time.Now().After(deadline) {
			t.Fatalf("%d handlers are still referenced", live.Load())
		}
		runtime.GC()
	}
}

func TestHandlersAreReleased(t *testing.T) {
	for name, end := range map[string]func(*testing.T, *App){
		"by Close": func(_ *testing.T, app *App) { app.Close() },
		"by Shutdown": func(t *testing.T, app *App) {
			if err := shutDown(t, startTestServer(t, app)); err != nil {
				t.Fatalf("Shutdown: %v", err)
			}
		},
	} {
		t.Run(name, func(t *testing.T) {
			var live atomic.Int64
			app := newTestApp(t, 0)
			for i := range 100 {
				if err := app.Get(fmt.Sprintf("/%d", i), trackedHandler(&live)); err != nil {
					t.Fatalf("Get: %v", err)
				}
			}
			runtime.GC()
			if live.Load() == 0 {
				t.Fatal("no handler is live before the app ends, so this test cannot see a release")
			}
			end(t, app)
			waitForRelease(t, &live)
		})
	}
}

// residentBytes reads the resident set size of this process.
func residentBytes(t *testing.T) int64 {
	t.Helper()
	statm, err := os.ReadFile("/proc/self/statm")
	if err != nil {
		t.Skipf("no resident set size on %s: %v", runtime.GOOS, err)
	}
	pages, err := strconv.ParseInt(strings.Fields(string(statm))[1], 10, 64)
	if err != nil {
		t.Fatalf("parse %q: %v", statm, err)
	}
	return pages * int64(os.Getpagesize())
}

// The go:leak-check task runs this test with -asan, where LeakSanitizer reports every C string that is
// not freed. The size check below finds the same leak without a sanitizer. Neither runs while this file
// has the spikard_server_abi build tag (#253): the C library lacks functions that the server calls.
func TestRegisteringRoutesFreesTheirPaths(t *testing.T) {
	const (
		rounds         = 10
		routesPerRound = 1000
		pathBytes      = 16 << 10
	)
	padding := strings.Repeat("a", pathBytes)
	handler := respondWith("")
	register := func(routes int) {
		app, err := NewApp()
		if err != nil {
			t.Fatalf("NewApp: %v", err)
		}
		defer app.Close()
		for i := range routes {
			if err := app.Get(fmt.Sprintf("/%d/%s", i, padding), handler); err != nil {
				t.Fatalf("Get: %v", err)
			}
		}
	}

	register(routesPerRound)
	runtime.GC()
	before := residentBytes(t)
	for range rounds {
		register(routesPerRound)
	}
	runtime.GC()
	const leaked = rounds * routesPerRound * pathBytes
	if growth := residentBytes(t) - before; growth > leaked/2 {
		t.Errorf("memory grows by %d bytes over 10,000 routes; leaking every path takes %d", growth, leaked)
	}
}
