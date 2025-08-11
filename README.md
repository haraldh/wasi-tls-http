# WASI TLS HTTP

A WebAssembly component demonstrating TLS and HTTP functionality using WASI Preview 2.

## Prerequisites

- Rust with `wasm32-wasip2` target
- wasmtime

If you're using Nix, simply run:
```bash
nix develop
```

Otherwise, install the target manually:
```bash
rustup target add wasm32-wasip2
```

## Building

Compile the project to WebAssembly:

```bash
cargo build --release --target wasm32-wasip2
```

## Running

Run the compiled WebAssembly module with wasmtime:

```bash
wasmtime -S tcp=y -S allow-ip-name-lookup=y -S inherit-network=y -S cli=y -S tls=y target/wasm32-wasip2/release/wasi-tls-http.wasm
```

### Wasmtime Flags

- `-S tcp=y` - Enable TCP sockets
- `-S allow-ip-name-lookup=y` - Allow DNS resolution
- `-S inherit-network=y` - Inherit network access from host
- `-S cli=y` - Enable CLI access
- `-S tls=y` - Enable TLS support
