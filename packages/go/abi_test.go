package spikard

import (
	"strings"
	"testing"
)

func TestCheckABIVersionRejectsAnotherLibrary(t *testing.T) {
	// The package did not panic when it was loaded, so the version of the loaded library is accepted.
	accepted := 0
	for version := uint32(0); version < 100; version++ {
		err := checkABIVersion(version)
		if err == nil {
			accepted++
			continue
		}
		for _, part := range []string{"but this binding needs ABI version", "install the library and the binding of one release"} {
			if !strings.Contains(err.Error(), part) {
				t.Errorf("version %d: %q is not in %q", version, part, err)
			}
		}
	}
	if accepted != 1 {
		t.Errorf("accepted %d versions, want 1", accepted)
	}
}
