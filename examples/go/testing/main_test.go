package main

// region: test
import (
	"io"
	"net/http"
	"strings"
	"testing"

	spikard "github.com/Goldziher/spikard/packages/go"
)

func TestTheHandlerAddsTheNumbers(t *testing.T) {
	result, err := add(t.Context(), nil, Numbers{Numbers: []int{1, 2, 3}})
	if err != nil {
		t.Fatal(err)
	}
	if sum := result.(map[string]int)["sum"]; sum != 6 {
		t.Errorf("sum = %d, want 6", sum)
	}
}

func TestTheRouteAddsTheNumbers(t *testing.T) {
	app, err := newApp()
	if err != nil {
		t.Fatal(err)
	}
	// Close also frees an app that has not started.
	defer app.Close()

	// Port 0 makes the system choose a free port.
	host, port := "127.0.0.1", uint16(0)
	if configErr := app.Config(&spikard.ServerConfig{Host: &host, Port: &port}); configErr != nil {
		t.Fatal(configErr)
	}
	server, err := app.Start(t.Context())
	if err != nil {
		t.Fatal(err)
	}
	defer server.Shutdown(t.Context())

	url := "http://" + server.Addr().String() + "/sum"
	response, err := http.Post(url, "application/json", strings.NewReader(`{"numbers":[4,5]}`))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	body, err := io.ReadAll(response.Body)
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != http.StatusOK || string(body) != `{"sum":9}` {
		t.Errorf("response = %d %s, want 200 {\"sum\":9}", response.StatusCode, body)
	}
}

// endregion
