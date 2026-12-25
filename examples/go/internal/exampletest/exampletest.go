// Package exampletest serves an example on a free port and calls it over HTTP.
package exampletest

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"testing"
	"time"

	spikard "github.com/Goldziher/spikard/packages/go"
)

const requestTimeout = 20 * time.Second

// Start serves the app that newApp returns until the test ends, and returns its base URL.
func Start(t *testing.T, newApp func() (*spikard.TypedApp, error)) string {
	t.Helper()
	app, err := newApp()
	if err != nil {
		t.Fatalf("create the app: %v", err)
	}
	t.Cleanup(app.Close)
	host, port := "127.0.0.1", uint16(0)
	if configErr := app.Config(&spikard.ServerConfig{Host: &host, Port: &port}); configErr != nil {
		t.Fatalf("configure the app: %v", configErr)
	}
	server, err := app.Start(t.Context())
	if err != nil {
		t.Fatalf("start the app: %v", err)
	}
	t.Cleanup(func() {
		// The context of the test is cancelled before a cleanup function runs.
		if stopErr := server.Shutdown(context.Background()); stopErr != nil {
			t.Errorf("stop the app: %v", stopErr)
		}
	})
	return "http://" + server.Addr().String()
}

// Response is a response with a decoded JSON body.
type Response struct {
	Status      int
	ContentType string
	Body        string
	JSON        map[string]any
}

// Request sends one request. An empty body sends none.
func Request(t *testing.T, method, url, body string) Response {
	t.Helper()
	request, err := http.NewRequestWithContext(t.Context(), method, url, strings.NewReader(body))
	if err != nil {
		t.Fatalf("create the request: %v", err)
	}
	if body != "" {
		request.Header.Set("Content-Type", "application/json")
	}
	client := http.Client{Timeout: requestTimeout, Transport: &http.Transport{DisableKeepAlives: true}}
	response, err := client.Do(request)
	if err != nil {
		t.Fatalf("send the request: %v", err)
	}
	defer response.Body.Close()
	content, err := io.ReadAll(response.Body)
	if err != nil {
		t.Fatalf("read the response: %v", err)
	}
	result := Response{
		Status:      response.StatusCode,
		ContentType: response.Header.Get("Content-Type"),
		Body:        string(content),
	}
	if strings.Contains(result.ContentType, "json") {
		if err := json.Unmarshal(content, &result.JSON); err != nil {
			t.Fatalf("decode the response: %v", err)
		}
	}
	return result
}

// ExpectJSON fails the test unless the response has this status and these members.
func (r Response) ExpectJSON(t *testing.T, status int, members map[string]any) {
	t.Helper()
	if r.Status != status {
		t.Errorf("status = %d, want %d: %s", r.Status, status, r.Body)
	}
	for name, want := range members {
		if got := r.JSON[name]; got != want {
			t.Errorf("%s = %v, want %v", name, got, want)
		}
	}
}
