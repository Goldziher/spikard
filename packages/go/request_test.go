//go:build spikard_server_abi

package spikard

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"strings"
	"testing"
	"time"
)

// serveApp starts app and shuts it down when the test ends. It returns the base URL.
func serveApp(t *testing.T, app *App) string {
	t.Helper()
	server := startTestServer(t, app)
	t.Cleanup(func() {
		if err := shutDown(t, server); err != nil {
			t.Errorf("Shutdown: %v", err)
		}
	})
	return "http://" + server.Addr().String()
}

type answer struct {
	status int
	header http.Header
	body   []byte
}

func send(t *testing.T, request *http.Request) answer {
	t.Helper()
	client := http.Client{Timeout: testTimeout}
	response, err := client.Do(request)
	if err != nil {
		t.Fatalf("%s %s: %v", request.Method, request.URL, err)
	}
	defer response.Body.Close()
	body, err := io.ReadAll(response.Body)
	if err != nil {
		t.Fatalf("read the body of %s %s: %v", request.Method, request.URL, err)
	}
	return answer{response.StatusCode, response.Header, body}
}

func newHTTPRequest(t *testing.T, method, url string, body io.Reader) *http.Request {
	t.Helper()
	request, err := http.NewRequestWithContext(t.Context(), method, url, body)
	if err != nil {
		t.Fatalf("NewRequest: %v", err)
	}
	return request
}

func problemOf(t *testing.T, got answer) map[string]any {
	t.Helper()
	if contentType := got.header.Get("Content-Type"); !strings.HasPrefix(contentType, "application/problem+json") {
		t.Errorf("the content type is %q, want application/problem+json", contentType)
	}
	var problem map[string]any
	if err := json.Unmarshal(got.body, &problem); err != nil {
		t.Fatalf("the body %q is not a problem: %v", got.body, err)
	}
	return problem
}

func TestHandlerReadsTheRequest(t *testing.T) {
	app := newTestApp(t, 0)
	err := app.Get("/users/{id}", func(_ context.Context, req *Request) (*Response, error) {
		cookie, err := req.Cookie("session")
		if err != nil {
			return nil, err
		}
		return JSON(http.StatusOK, map[string]any{
			"method": req.Method(),
			"path":   req.Path(),
			"id":     req.PathParam("id"),
			"tags":   req.Query()["tag"],
			"trace":  req.Header().Get("X-Trace"),
			"accept": req.Header().Values("Accept"),
			"cookie": cookie.Value,
		})
	})
	if err != nil {
		t.Fatalf("Get: %v", err)
	}
	request := newHTTPRequest(t, http.MethodGet, serveApp(t, app)+"/users/42?tag=a&tag=b%20c", http.NoBody)
	request.Header.Set("X-Trace", "abc")
	request.Header.Add("Accept", "text/html")
	request.Header.Add("Accept", "application/json")
	request.AddCookie(&http.Cookie{Name: "session", Value: "s1"})

	got := send(t, request)
	const want = `{"accept":["text/html","application/json"],"cookie":"s1","id":"42","method":"GET",` +
		`"path":"/users/42","tags":["a","b c"],"trace":"abc"}`
	if got.status != http.StatusOK || string(got.body) != want {
		t.Errorf("the handler sees %d %s, want %s", got.status, got.body, want)
	}
}

func TestHandlerReadsTheRawBody(t *testing.T) {
	want := []byte{0, 0xff, 'a', 0, 0xc3, 0x28}
	app := newTestApp(t, 0)
	received := make(chan []byte, 1)
	if err := app.Post("/raw", func(_ context.Context, req *Request) (*Response, error) {
		received <- req.Body()
		return nil, nil
	}); err != nil {
		t.Fatalf("Post: %v", err)
	}
	request := newHTTPRequest(t, http.MethodPost, serveApp(t, app)+"/raw", bytes.NewReader(want))
	request.Header.Set("Content-Type", "application/octet-stream")
	if got := send(t, request); got.status != http.StatusNoContent || len(got.body) != 0 {
		t.Errorf("a nil response answers %d %q, want 204 without a body", got.status, got.body)
	}
	if got := <-received; !bytes.Equal(got, want) {
		t.Errorf("the handler receives %v, want %v", got, want)
	}
}

func TestDecodeBody(t *testing.T) {
	type user struct {
		Name string `json:"name"`
		Age  int    `json:"age"`
	}
	for name, test := range map[string]struct {
		body   string
		want   user
		status int
		detail string
	}{
		"fits":      {body: `{"name":"Ada","age":36}`, want: user{Name: "Ada", Age: 36}},
		"empty":     {status: http.StatusBadRequest, detail: "no JSON or form body"},
		"malformed": {body: `{"name":`, status: http.StatusBadRequest, detail: "not valid JSON"},
		"mismatch":  {body: `{"age":"old"}`, status: http.StatusUnprocessableEntity, detail: `"age"`},
	} {
		t.Run(name, func(t *testing.T) {
			got, err := DecodeBody[user](&Request{bodyJSON: json.RawMessage(test.body)})
			if test.status == 0 {
				if err != nil || got != test.want {
					t.Errorf("DecodeBody returns %+v, %v, want %+v", got, err, test.want)
				}
				return
			}
			failure, ok := errors.AsType[*HTTPError](err)
			if !ok || failure.Status != test.status || !strings.Contains(failure.Detail, test.detail) {
				t.Errorf("DecodeBody returns %v, want status %d with %q", err, test.status, test.detail)
			}
		})
	}
}

func TestContextEndsWhenTheClientDisconnects(t *testing.T) {
	app := newTestApp(t, 0)
	entered, ended := make(chan struct{}), make(chan error, 1)
	if err := app.Get("/wait", func(ctx context.Context, _ *Request) (*Response, error) {
		close(entered)
		select {
		case <-ctx.Done():
			ended <- ctx.Err()
		case <-time.After(testTimeout):
			ended <- nil
		}
		return nil, ctx.Err()
	}); err != nil {
		t.Fatalf("Get: %v", err)
	}
	address := strings.TrimPrefix(serveApp(t, app), "http://")
	connection, err := net.Dial("tcp", address)
	if err != nil {
		t.Fatalf("dial: %v", err)
	}
	if _, err := fmt.Fprintf(connection, "GET /wait HTTP/1.1\r\nHost: %s\r\n\r\n", address); err != nil {
		t.Fatalf("send the request: %v", err)
	}
	<-entered
	if err := connection.Close(); err != nil {
		t.Fatalf("disconnect: %v", err)
	}
	if err := <-ended; !errors.Is(err, context.Canceled) {
		t.Errorf("the context of the handler ends with %v, want context.Canceled", err)
	}
}

func TestErrorsBecomeProblems(t *testing.T) {
	const secret = "password of the database"
	const serverError = "https://goldziher.github.io/spikard/errors/internal-server-error"
	for name, test := range map[string]struct {
		handler func() (*Response, error)
		status  int
		typeURI string
		detail  string
	}{
		"HTTP error": {
			handler: func() (*Response, error) { return nil, NewHTTPError(http.StatusNotFound, "no user 42") },
			status:  http.StatusNotFound,
			typeURI: "https://goldziher.github.io/spikard/errors/not-found",
			detail:  "no user 42",
		},
		"wrapped HTTP error": {
			handler: func() (*Response, error) {
				return nil, fmt.Errorf("%s: %w", secret, NewHTTPError(http.StatusTeapot, "short and stout"))
			},
			status:  http.StatusTeapot,
			typeURI: "about:blank",
			detail:  "short and stout",
		},
		"HTTP error with a status that is not an error": {
			handler: func() (*Response, error) { return nil, NewHTTPError(http.StatusOK, secret) },
			status:  http.StatusInternalServerError,
			typeURI: serverError,
		},
		"plain error": {
			handler: func() (*Response, error) { return nil, errors.New(secret) },
			status:  http.StatusInternalServerError,
			typeURI: serverError,
		},
		"panic": {
			handler: func() (*Response, error) { panic(secret) },
			status:  http.StatusInternalServerError,
			typeURI: serverError,
		},
		"content that is not JSON": {
			handler: func() (*Response, error) {
				content := json.RawMessage(secret)
				return &Response{Content: &content}, nil
			},
			status:  http.StatusInternalServerError,
			typeURI: serverError,
		},
	} {
		t.Run(name, func(t *testing.T) {
			app := newTestApp(t, 0)
			if err := app.Get("/fail", func(context.Context, *Request) (*Response, error) {
				return test.handler()
			}); err != nil {
				t.Fatalf("Get: %v", err)
			}
			if err := app.Get("/ok", respondWith("still serving")); err != nil {
				t.Fatalf("Get: %v", err)
			}
			url := serveApp(t, app)

			got := send(t, newHTTPRequest(t, http.MethodGet, url+"/fail", http.NoBody))
			problem := problemOf(t, got)
			if got.status != test.status || problem["status"] != float64(test.status) || problem["type"] != test.typeURI {
				t.Errorf("the handler answers %d %v, want status %d and type %s", got.status, problem, test.status, test.typeURI)
			}
			if test.detail != "" && problem["detail"] != test.detail {
				t.Errorf("the detail is %v, want %q", problem["detail"], test.detail)
			}
			if strings.Contains(string(got.body), secret) {
				t.Errorf("the problem %s carries the text of the error", got.body)
			}
			if status, body, err := get(url + "/ok"); err != nil || status != http.StatusOK || body != "still serving" {
				t.Errorf("the next request ends with %d %q, %v", status, body, err)
			}
		})
	}
}

func TestExtensionsCannotReplaceAStandardMember(t *testing.T) {
	failure := NewHTTPError(http.StatusConflict, "")
	failure.Extensions = map[string]any{"status": 1, "detail": "forged", "retry": true}
	response, err := failure.response()
	if err != nil {
		t.Fatalf("response: %v", err)
	}
	var problem map[string]any
	if err := json.Unmarshal(*response.Content, &problem); err != nil {
		t.Fatalf("Unmarshal: %v", err)
	}
	if _, ok := problem["detail"]; ok || problem["status"] != float64(http.StatusConflict) || problem["retry"] != true {
		t.Errorf("the problem is %v", problem)
	}
}

func TestErrorsAsDistinguishesTheCoreErrors(t *testing.T) {
	isApp := func(err error) bool { _, ok := errors.AsType[*AppError](err); return ok }
	isSchema := func(err error) bool { _, ok := errors.AsType[*SchemaError](err); return ok }
	isGraphQL := func(err error) bool { _, ok := errors.AsType[*GraphQLError](err); return ok }
	isNative := func(err error) bool { _, ok := errors.AsType[*NativeError](err); return ok }
	for name, test := range map[string]struct {
		record   GraphQLError
		is       func(error) bool
		sentinel error
	}{
		"app":                  {GraphQLError{Code: "Server"}, isApp, ErrServer},
		"schema":               {GraphQLError{Code: "BuildingFailed"}, isSchema, ErrBuildingFailed},
		"shared, from schema":  {GraphQLError{Code: "DepthLimitExceeded"}, isSchema, ErrSchemaDepthLimitExceeded},
		"shared, from GraphQL": {GraphQLError{Code: "DepthLimitExceeded", StatusCode: 422}, isGraphQL, nil},
		"GraphQL":              {GraphQLError{Code: "NotFound", StatusCode: 404, sentinel: ErrNotFound}, isGraphQL, ErrNotFound},
		"native":               {GraphQLError{Code: "4"}, isNative, nil},
	} {
		t.Run(name, func(t *testing.T) {
			record := test.record
			err := fmt.Errorf("wrapped: %w", typedError(&record))
			if !test.is(err) {
				t.Errorf("the error is %v of type %T", err, errors.Unwrap(err))
			}
			matches := 0
			for _, is := range []func(error) bool{isApp, isSchema, isGraphQL, isNative} {
				if is(err) {
					matches++
				}
			}
			if matches != 1 {
				t.Errorf("the error has %d types", matches)
			}
			if test.sentinel != nil && !errors.Is(err, test.sentinel) {
				t.Errorf("the error does not wrap %v", test.sentinel)
			}
		})
	}
}

func TestBindFailureIsAnAppError(t *testing.T) {
	listener, err := net.Listen("tcp", net.JoinHostPort(localhost, "0"))
	if err != nil {
		t.Fatalf("listen: %v", err)
	}
	defer listener.Close()
	_, err = newTestApp(t, portOf(t, listener.Addr())).Start(t.Context())
	if _, ok := errors.AsType[*AppError](err); !ok {
		t.Errorf("Start returns %v, want an *AppError", err)
	}
	if _, ok := errors.AsType[*SchemaError](err); ok {
		t.Errorf("Start returns %v, which is a *SchemaError", err)
	}
}
