#!/bin/sh
# Builds the app on Linux and puts the program in the "dist" folder.
# Run "./build.sh run" to start the app after building.
set -e
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null 2>&1; then
    echo "Rust is not installed. Install it from https://rustup.rs and run this again."
    echo "You also need a C linker: sudo apt install build-essential"
    exit 1
fi

echo "Building Multi-threaded Number Processing. The first build takes a few minutes..."
cargo build --release
mkdir -p dist
cp target/release/mt-number-processing dist/
echo "Done. The program is dist/mt-number-processing"

if [ "$1" = "run" ]; then
    ./dist/mt-number-processing
fi
