package main

import (
	"net/http"
	"reflect"
	"testing"

	"github.com/Goldziher/spikard/examples/go/internal/exampletest"
)

func TestAValidOrderReachesTheHandler(t *testing.T) {
	url := exampletest.Start(t, newApp) + "/orders"

	response := exampletest.Request(t, http.MethodPost, url, `{"item":"tea","quantity":2}`)

	response.ExpectJSON(t, http.StatusOK, map[string]any{"item": "tea", "quantity": 2.0})
}

func TestEveryInvalidFieldIsReported(t *testing.T) {
	url := exampletest.Start(t, newApp) + "/orders"

	response := exampletest.Request(t, http.MethodPost, url, `{"quantity":"two"}`)

	response.ExpectJSON(t, http.StatusUnprocessableEntity, map[string]any{
		"title":  "Request Validation Failed",
		"detail": "2 validation errors in request",
	})
	got := map[string]string{}
	failures, _ := response.JSON["errors"].([]any)
	for _, failure := range failures {
		members := failure.(map[string]any)
		loc := members["loc"].([]any)
		got[loc[len(loc)-1].(string)] = members["type"].(string)
	}
	if want := map[string]string{"item": "missing", "quantity": "int_parsing"}; !reflect.DeepEqual(got, want) {
		t.Errorf("errors = %v, want %v", got, want)
	}
}

func TestMalformedJSONIsABadRequest(t *testing.T) {
	url := exampletest.Start(t, newApp) + "/orders"

	response := exampletest.Request(t, http.MethodPost, url, `{"item":`)

	response.ExpectJSON(t, http.StatusBadRequest, map[string]any{"detail": "Invalid JSON in request body"})
}
