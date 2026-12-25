package dev.spikard;

/** The function in {@code plant.rs}. */
final class PlantedLeak {
    private PlantedLeak() {
    }

    static native int leak();
}
