package spikard

import (
	"fmt"
	"strings"
	"testing"
)

// Every path crosses into the native library as a C string that the binding must free. The go:leak-check
// task runs this test with -asan, and LeakSanitizer fails the run for every string that is not freed.
// Without -asan it only shows that the routes can be built.
func TestBuildingRoutesFreesTheirPaths(t *testing.T) {
	const routes = 10_000
	padding := strings.Repeat("a", 1<<10)
	for i := range routes {
		route, err := RouteBuilderNew(MethodGet, fmt.Sprintf("/%d/%s", i, padding))
		if err != nil {
			t.Fatalf("RouteBuilderNew: %v", err)
		}
		route.Free()
	}
}
