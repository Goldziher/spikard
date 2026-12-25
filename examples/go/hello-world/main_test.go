package main

import (
	"net/http"
	"strings"
	"testing"

	"github.com/Goldziher/spikard/examples/go/internal/exampletest"
)

func TestTheRouteGreetsTheNameInThePath(t *testing.T) {
	response := exampletest.Request(t, http.MethodGet, exampletest.Start(t, newApp)+"/hello/Ada", "")

	response.ExpectJSON(t, http.StatusOK, map[string]any{"message": "Hello, Ada!"})
}

func TestAnUnknownPathIsNotFound(t *testing.T) {
	response := exampletest.Request(t, http.MethodGet, exampletest.Start(t, newApp)+"/goodbye/Ada", "")

	if response.Status != http.StatusNotFound {
		t.Errorf("status = %d, want %d", response.Status, http.StatusNotFound)
	}
	if strings.Contains(response.Body, "Ada") {
		t.Errorf("a route answered: %s", response.Body)
	}
}
