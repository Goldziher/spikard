// Command testing is an application whose handlers can be tested directly.
package main

// region: app
import (
	"context"
	"log"
	"os/signal"
	"syscall"

	spikard "github.com/Goldziher/spikard/packages/go"
)

// Numbers holds the numbers to add.
type Numbers struct {
	Numbers []int `json:"numbers"`
}

// add receives the decoded body as the type that the route names.
func add(_ context.Context, _ *spikard.Request, dto any) (any, error) {
	sum := 0
	for _, number := range dto.(Numbers).Numbers {
		sum += number
	}
	return map[string]int{"sum": sum}, nil
}

func newApp() (*spikard.TypedApp, error) {
	app, err := spikard.NewTypedApp()
	if err != nil {
		return nil, err
	}
	return app, app.Post("/sum", Numbers{}, add)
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
