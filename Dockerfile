# Source builds use the same dashboard toolchain as CI.
FROM node:22-bookworm-slim AS web-builder
COPY --from=oven/bun:1.5.0 /usr/local/bin/bun /usr/local/bin/bun
WORKDIR /src/web
COPY web/package.json web/bun.lock ./
RUN bun ci
COPY web/ ./
RUN bun run typecheck && bun run build

FROM rust:1-bookworm AS rust-builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY src ./src
COPY benches ./benches
COPY --from=web-builder /src/web/dist ./web/dist
RUN cargo build --locked --release --bin ai-relay-gateway

# The release workflow overrides this stage with a named BuildKit context
# containing the verified tarball binary, skipping both source builders.
FROM scratch AS gateway-binary
COPY --from=rust-builder /src/target/release/ai-relay-gateway /ai-relay-gateway

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin gateway \
    && mkdir -p /data \
    && chown -R gateway:gateway /data

COPY --from=gateway-binary /ai-relay-gateway /usr/local/bin/ai-relay-gateway

USER gateway
WORKDIR /data
RUN ["/usr/local/bin/ai-relay-gateway", "--version"]

ENV GATEWAY_HOST=0.0.0.0 \
    GATEWAY_PORT=8080 \
    ALLOW_PUBLIC_BIND=true \
    DATABASE_PATH=/data/gateway.db \
    LOG_FORMAT=json

EXPOSE 8080
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8080/healthz || exit 1

ENTRYPOINT ["/usr/local/bin/ai-relay-gateway"]
CMD ["serve"]
