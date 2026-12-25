package spikard

import (
	"encoding/json"
	"errors"
	"strings"
	"testing"
)

func registeredHandlers() int {
	handlerRegistryMu.Lock()
	defer handlerRegistryMu.Unlock()
	return len(handlerRegistry)
}

func respondEmpty([]byte) ([]byte, error) {
	return []byte(`{"content":null,"status_code":204,"headers":{}}`), nil
}

func postBuilder(t *testing.T) *RouteBuilder {
	t.Helper()
	builder, err := RouteBuilderNew(MethodPost, "/items")
	if err != nil {
		t.Fatalf("create builder: %v", err)
	}
	t.Cleanup(func() { builder.Free() })
	return builder
}

func TestCloseReleasesEveryHandler(t *testing.T) {
	before := registeredHandlers()
	app, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	if err := app.Get(respondEmpty, "/items"); err != nil {
		t.Fatalf("register path: %v", err)
	}
	if err := app.RegisterRoute(respondEmpty, postBuilder(t)); err != nil {
		t.Fatalf("register builder: %v", err)
	}
	if got := registeredHandlers() - before; got != 2 {
		t.Fatalf("%d handlers are registered, want 2", got)
	}

	app.Close()
	if got := registeredHandlers() - before; got != 0 {
		t.Errorf("%d handlers are left after Close, want 0", got)
	}
}

func TestFailedRegistrationReportsTheLastErrorAndReleasesTheHandler(t *testing.T) {
	before := registeredHandlers()
	app, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	defer app.Close()

	err = app.RegisterRoute(respondEmpty, postBuilder(t).RequestSchemaJSON(json.RawMessage(`{"type":12}`)))
	if err == nil {
		t.Fatal("the invalid schema was accepted")
	}
	if !errors.Is(err, ErrRoute) {
		t.Errorf("%v is not ErrRoute", err)
	}
	if !strings.Contains(err.Error(), "register route: ") || !strings.Contains(err.Error(), "chema") {
		t.Errorf("%q does not hold the last error of the library", err)
	}
	if got := registeredHandlers() - before; got != 0 {
		t.Errorf("%d handlers are left after the failure, want 0", got)
	}
}
