{
  description = "Development environment for wasm-tls-test with wasmtime and Rust wasm32-wasip2";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, flake-utils, rust-overlay }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        overlays = [ (import rust-overlay) ];
        pkgs = import nixpkgs {
          inherit system overlays;
        };

        rustToolchain = pkgs.rust-bin.stable.latest.default.override {
          extensions = [ "rust-src" "rust-analyzer" ];
          targets = [ "wasm32-wasip2" ];
        };
      in
      {
        devShells.default = pkgs.mkShell {
          buildInputs = with pkgs; [
            rustToolchain
            wasmtime
            cargo-watch
          ];

          shellHook = ''
            echo "Development environment loaded!"
            echo "Rust version: $(rustc --version)"
            echo "Wasmtime version: $(wasmtime --version)"
            echo "Available targets: $(rustup target list --installed 2>/dev/null || rustc --print target-list | grep wasm32-wasip2)"
          '';
        };
      }
    );
}
