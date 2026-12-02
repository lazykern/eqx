# Build & development tasks for eqx

default: build

# Build release target/eqx.app for host architecture
build:
    ./scripts/bundle.sh

# Fast dev build (debug Rust with optimized eqx-dsp, Swift -Onone)
dev:
    ./scripts/bundle.sh --dev

# Build universal (arm64 + x86_64) target/eqx.app
build-universal:
    ./scripts/bundle.sh --universal

# Build and install to ~/Applications/eqx.app and ~/.local/bin/eqx
install: build
    ./scripts/install.sh

# Fast dev build and install locally
install-dev: dev
    ./scripts/install.sh

# Create and import a local 'eqx-dev' code-signing certificate
setup-sign:
    ./scripts/setup-sign.sh

# Build universal .dmg, .zip, and SHA256 checksums in target/dist/
package:
    ./scripts/package.sh

# Run workspace tests
test:
    cargo test --workspace

# Run clippy across all targets
lint:
    cargo clippy --all-targets -- -D warnings

# Clear cached Swift/icon bundle artifacts and dist output
clean:
    rm -rf target/bundle-cache target/eqx.app target/dist
