# syntax=docker/dockerfile:1

# ---- build stage: toolchain lives here only ----
FROM rust:1-slim-bookworm AS build
WORKDIR /src

# Cache dependencies in their own layer: build a stub first, then the real source.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
 && cargo build --release \
 && rm -rf src target/release/family-branch* target/release/deps/family_branch* \
      target/release/.fingerprint/family-branch-*

# COPY keeps host mtimes (older than the stub), so touch to force a real rebuild.
COPY src ./src
RUN touch src/main.rs && cargo build --release

# ---- runtime stage: just the binary ----
FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /data fb \
 && mkdir -p /data && chown fb /data
COPY --from=build /src/target/release/family-branch /usr/local/bin/family-branch
USER fb
ENV DB_PATH=/data/family-branch.db BIND_ADDR=0.0.0.0:8000
VOLUME /data
EXPOSE 8000
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s \
  CMD ["/usr/local/bin/family-branch", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/family-branch"]
