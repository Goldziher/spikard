//go:build spikard_server_abi

package spikard

import (
	"context"
	"io"
	"net/http"
	"testing"
)

// The claims of this token include "sub": "user123", and it expires in 2053.
const claimsToken = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9." +
	"eyJzdWIiOiJ1c2VyMTIzIiwiZXhwIjoyNjI2NzgzOTQ2LCJpYXQiOjE3NjI3ODM5NDYsImF1ZCI6WyJodHRwczovL2FwaS5leGFt" +
	"cGxlLmNvbSJdLCJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20ifQ." +
	"TpRpCJeXROQ12-ehRCVZm6EgN7Dn6QpfoekxJvnzgQg"

func subjectHandler(_ context.Context, req *Request) (*Response, error) {
	claims, err := req.Claims()
	if err != nil {
		return nil, err
	}
	return JSON(http.StatusOK, map[string]any{"sub": claims["sub"]})
}

func TestHandlerReadsTheSubjectOfAVerifiedToken(t *testing.T) {
	app := newTestApp(t, 0)
	builder, err := RouteBuilderNew(MethodGet, "/me")
	if err != nil {
		t.Fatalf("RouteBuilderNew: %v", err)
	}
	issuer := "https://auth.example.com"
	secured, err := builder.JwtAuth(JwtConfig{
		Key:      JwtKeySourceSecret{Secret: "test-secret-key-do-not-use-in-production"},
		Audience: []string{"https://api.example.com"},
		Issuer:   &issuer,
	})
	if err != nil {
		t.Fatalf("JwtAuth: %v", err)
	}
	t.Cleanup(secured.Free)
	if err := app.RegisterRoute(secured, subjectHandler); err != nil {
		t.Fatalf("RegisterRoute: %v", err)
	}
	if err := app.Get("/anonymous", subjectHandler); err != nil {
		t.Fatalf("Get: %v", err)
	}
	server := startTestServer(t, app)

	for path, want := range map[string]string{"/me": `{"sub":"user123"}`, "/anonymous": `{"sub":null}`} {
		request, err := http.NewRequestWithContext(t.Context(), http.MethodGet, "http://"+server.Addr().String()+path, nil)
		if err != nil {
			t.Fatalf("request: %v", err)
		}
		request.Header.Set("Authorization", "Bearer "+claimsToken)
		client := http.Client{Timeout: testTimeout}
		response, err := client.Do(request)
		if err != nil {
			t.Fatalf("GET %s: %v", path, err)
		}
		body, err := io.ReadAll(response.Body)
		response.Body.Close()
		if err != nil {
			t.Fatalf("read %s: %v", path, err)
		}
		if response.StatusCode != http.StatusOK || string(body) != want {
			t.Errorf("GET %s answers %d %s, want 200 %s", path, response.StatusCode, body, want)
		}
	}
	if err := shutDown(t, server); err != nil {
		t.Errorf("Shutdown: %v", err)
	}
}
