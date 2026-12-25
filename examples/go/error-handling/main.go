// Command error-handling answers failures as RFC 9457 problem details.
package main

// region: app
import (
	"context"
	"errors"
	"log"
	"net/http"
	"os/signal"
	"syscall"

	spikard "github.com/Goldziher/spikard/packages/go"
)

var orders = map[string]string{"1": "open", "2": "shipped"}

func showOrder(_ context.Context, req *spikard.Request, _ any) (any, error) {
	status, found := orders[req.PathParam("order_id")]
	if !found {
		return nil, spikard.NewHTTPError(http.StatusNotFound, "There is no such order")
	}
	return map[string]string{"status": status}, nil
}

func cancelOrder(_ context.Context, req *spikard.Request, _ any) (any, error) {
	switch orders[req.PathParam("order_id")] {
	case "":
		return nil, spikard.NewHTTPError(http.StatusNotFound, "There is no such order")
	case "shipped":
		return nil, spikard.NewHTTPError(http.StatusConflict, "A shipped order cannot be cancelled")
	default:
		return map[string]string{"status": "cancelled"}, nil
	}
}

// exportOrders fails. The client gets a 500 problem without the text of the error.
func exportOrders(context.Context, *spikard.Request, any) (any, error) {
	return nil, errors.New("no connection to orders.internal")
}

func newApp() (*spikard.TypedApp, error) {
	app, err := spikard.NewTypedApp()
	if err != nil {
		return nil, err
	}
	return app, errors.Join(
		app.Get("/orders/{order_id}", nil, showOrder),
		app.Delete("/orders/{order_id}", nil, cancelOrder),
		app.Get("/export", nil, exportOrders),
	)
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
