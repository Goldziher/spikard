// Command hello-world serves a route that returns JSON and reads a path parameter.
package main

// region: app
import (
	"context"
	"log"
	"os/signal"
	"syscall"

	spikard "github.com/Goldziher/spikard/packages/go"
)

func newApp() (*spikard.TypedApp, error) {
	app, err := spikard.NewTypedApp()
	if err != nil {
		return nil, err
	}
	err = app.Get("/hello/{name}", nil, func(_ context.Context, req *spikard.Request, _ any) (any, error) {
		return map[string]string{"message": "Hello, " + req.PathParam("name") + "!"}, nil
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
