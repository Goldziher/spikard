package main

import (
	"net/http"
	"strings"
	"testing"

	"github.com/Goldziher/spikard/examples/go/internal/exampletest"
)

const problemContentType = "application/problem+json"

func TestAKnownOrderIsReturned(t *testing.T) {
	response := exampletest.Request(t, http.MethodGet, exampletest.Start(t, newApp)+"/orders/1", "")

	response.ExpectJSON(t, http.StatusOK, map[string]any{"status": "open"})
}

func TestAnUnknownOrderIsANotFoundProblem(t *testing.T) {
	response := exampletest.Request(t, http.MethodGet, exampletest.Start(t, newApp)+"/orders/9", "")

	expectProblem(t, response, http.StatusNotFound, "not_found", "There is no such order")
}

func TestTheCancellationOfAShippedOrderIsAConflict(t *testing.T) {
	url := exampletest.Start(t, newApp)

	conflict := exampletest.Request(t, http.MethodDelete, url+"/orders/2", "")
	expectProblem(t, conflict, http.StatusConflict, "conflict", "A shipped order cannot be cancelled")

	cancelled := exampletest.Request(t, http.MethodDelete, url+"/orders/1", "")
	cancelled.ExpectJSON(t, http.StatusOK, map[string]any{"status": "cancelled"})
}

func TestAnUnexpectedErrorDoesNotReachTheClient(t *testing.T) {
	response := exampletest.Request(t, http.MethodGet, exampletest.Start(t, newApp)+"/export", "")

	if response.Status != http.StatusInternalServerError {
		t.Errorf("status = %d, want %d", response.Status, http.StatusInternalServerError)
	}
	if strings.Contains(response.Body, "orders.internal") {
		t.Errorf("the response holds the text of the error: %s", response.Body)
	}
}

func expectProblem(t *testing.T, response exampletest.Response, status int, code, detail string) {
	t.Helper()
	if !strings.HasPrefix(response.ContentType, problemContentType) {
		t.Errorf("content type = %q, want %q", response.ContentType, problemContentType)
	}
	response.ExpectJSON(t, status, map[string]any{"status": float64(status), "code": code, "detail": detail})
}
