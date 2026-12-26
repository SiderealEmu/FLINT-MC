#!/usr/bin/env bash
# Makes ../build/runner.wasm: .NET's runtime for WebAssembly together with what is between it and a Flint server. Every
# plugin in C# is a copy of it (../tool/Fit.cs). It takes the .NET SDK, 10 or newer, and Rust with the target wasm32-wasip1.
set -euo pipefail
cd "$(dirname "$0")"
dotnet restore pack.csproj --verbosity quiet
cargo build --release --locked --target wasm32-wasip1 --target-dir target
mkdir -p ../build
cp target/wasm32-wasip1/release/flint_plugin_dotnet.wasm ../build/runner.wasm
gzip -9 -n -c ../build/runner.wasm > ../build/runner.wasm.gz
