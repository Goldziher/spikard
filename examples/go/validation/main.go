// Command validation checks a request body against the schema of a struct.
package main

// region: app
import (
	"context"
	"log"
	"os/signal"
	"syscall"

	spikard "github.com/Goldziher/spikard/packages/go"
)

// Order is the body of a new order. A field that is not a pointer is required.
type Order struct {
	Item     string `json:"item"`
	Quantity int    `json:"quantity"`
}

func newApp() (*spikard.TypedApp, error) {
	app, err := spikard.NewTypedApp()
	if err != nil {
		return nil, err
	}
	// An invalid body gets a 422 response and never reaches the handler.
	err = app.Post("/orders", Order{}, func(_ context.Context, req *spikard.Request, _ any) (any, error) {
		return spikard.DecodeBody[Order](req)
	})
	return app, err
}

func main() {
	app, err := newApp()
	if err != nil {
		log.Fatal(err)
	}
	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGINT, syscall.SIGTERM)
	defer stop()

	// Run returns after the signal, once the requests in flight are answered.
	if err := app.Run(ctx); err != nil {
		log.Print(err)
	}
}

// endregion
