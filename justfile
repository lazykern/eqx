default:
    @just --list

# Run workspace tests
test:
    cargo test --workspace

# Fast dev bundle (debug Rust + optimized DSP, Swift -Onone, host arch)
dev:
    ./bundle.sh --dev

# Fast dev bundle and install locally
dev-install:
    ./bundle.sh --dev install

# Release bundle for host arch
build:
    ./bundle.sh

# Release bundle and install locally
install:
    ./bundle.sh install

# Universal release bundle (arm64 + x86_64)
universal:
    ./bundle.sh --universal

# Create and import local eqx-dev code-signing certificate
setup-sign:
    ./bundle.sh setup-sign

# Clean bundle cache and app bundle
clean:
    ./bundle.sh --clean
