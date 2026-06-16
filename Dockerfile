# syntax=docker/dockerfile:1

# ---- Build stage ---------------------------------------------------------
FROM rust:1.83-bookworm AS builder

WORKDIR /build

# Cache dependencies separately from source for faster rebuilds.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs \
    && cargo build --release \
    && rm -rf src

COPY . .
# Touch main so cargo rebuilds with the real sources.
RUN touch src/main.rs && cargo build --release

# ---- Runtime stage -------------------------------------------------------
# Minimal Debian image; git2 is statically linked but we keep CA certs and
# git for completeness of HTTPS operations.
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 10001 cameriere

COPY --from=builder /build/target/release/cameriere /usr/local/bin/cameriere

USER cameriere
WORKDIR /workspace

ENTRYPOINT ["cameriere"]
CMD ["--help"]
