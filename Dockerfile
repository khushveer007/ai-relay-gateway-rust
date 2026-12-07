# Stage 1: Build embedded React admin dashboard (Node is NOT included in final image)
FROM node:22-alpine AS web-builder
WORKDIR /src/web
COPY web/package.json web/package-lock.json* ./
RUN npm ci --no-audit --no-fund || npm install --no-audit --no-fund
COPY web/ ./
RUN npm run typecheck && npm run build

# Stage 2: Build Rust single binary (supports linux/amd64 and linux/arm64)
FROM rust:1.86-bookworm AS rust-builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY src ./src
COPY benches ./benches
COPY --from=web-builder /src/web/dist ./web/dist
RUN cargo build --release --bin ai-relay-gateway

# Stage 3: Minimal production runtime (no Node.js, non-root user)
FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin gateway \
    && mkdir -p /data \
    && chown -R gateway:gateway /data

COPY --from=rust-builder /src/target/release/ai-relay-gateway /usr/local/bin/ai-relay-gateway

USER gateway
WORKDIR /data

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
