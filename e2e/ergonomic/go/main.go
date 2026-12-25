// Ergonomic-layer smoke (Go / struct DTO).
//
// Exercises the ergonomic typed-handler + DTO API end-to-end: a typed handler
// whose body is a Go struct, hydrated by the ergonomic layer, with request
// validation delegated to the Rust core (invalid bodies -> 422 ProblemDetails).
//
// Asserts:
//   - a valid body   -> 2xx with the typed DTO serialized back
//   - an invalid body -> 422 ProblemDetails produced by the Rust CORE (not a
//     Go-side 400), proving validation is delegated to the core.
//
// Exit 0 = pass. Run from this directory with: go run .
package main

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
	"time"

	spikard "github.com/Goldziher/spikard/packages/go"
)

// CreateUser is the request DTO. Non-pointer fields are required; the JSON
// Schema derived from this type drives core-side validation.
type CreateUser struct {
	Name string `json:"name"`
	Age  int    `json:"age"`
}

const shutdownTimeout = 5 * time.Second

func post(baseURL string, payload map[string]any) (int, string, error) {
	data, _ := json.Marshal(payload)
	resp, err := http.Post(baseURL+"/users", "application/json", bytes.NewReader(data))
	if err != nil {
		return 0, "", err
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	return resp.StatusCode, string(body), nil
}

func run() (code int) {
	app, err := spikard.NewTypedApp()
	if err != nil {
		fmt.Println("FAIL: NewTypedApp:", err)
		return 1
	}

	err = app.Post("/users", CreateUser{}, func(_ context.Context, _ *spikard.Request, dto any) (any, error) {
		// The ergonomic layer hands us the validated, hydrated DTO.
		user := dto.(CreateUser)
		fmt.Printf("Handler received: %+v\n", user)
		return user, nil
	})
	if err != nil {
		fmt.Println("FAIL: register route:", err)
		return 1
	}

	host, port := "127.0.0.1", uint16(0)
	if err := app.Config(&spikard.ServerConfig{Host: &host, Port: &port}); err != nil {
		fmt.Println("FAIL: Config:", err)
		return 1
	}
	server, err := app.Start(context.Background())
	if err != nil {
		fmt.Println("FAIL: Start:", err)
		return 1
	}
	defer func() {
		ctx, cancel := context.WithTimeout(context.Background(), shutdownTimeout)
		defer cancel()
		if err := server.Shutdown(ctx); err != nil {
			fmt.Println("FAIL: Shutdown:", err)
			code = 1
		}
	}()
	baseURL := "http://" + server.Addr().String()

	// Valid request.
	status, body, err := post(baseURL, map[string]any{"name": "Alice", "age": 30})
	if err != nil {
		fmt.Println("FAIL: valid POST:", err)
		return 1
	}
	fmt.Printf("VALID   -> %d %s\n", status, body)
	if status < 200 || status >= 300 || !bytes.Contains([]byte(body), []byte("Alice")) {
		fmt.Println("FAIL: valid request did not return the typed DTO")
		return 1
	}

	// Invalid request (age is a string, not an integer).
	status2, body2, err := post(baseURL, map[string]any{"name": "Bob", "age": "not-a-number"})
	if err != nil {
		fmt.Println("FAIL: invalid POST:", err)
		return 1
	}
	fmt.Printf("INVALID -> %d %s\n", status2, body2)
	if status2 != 422 {
		fmt.Printf("FAIL: invalid body expected 422 from the core, got %d\n", status2)
		return 1
	}

	fmt.Println("ERGO SMOKE PASS (go)")
	return 0
}

func main() {
	os.Exit(run())
}
