# syntax=docker/dockerfile:1.7
# Novel Factory — Multi-Stage Single-Container Build (AGPL-3.0)
# Stage 1: Node 22 builds React 19 + Vite frontend into frontend/dist
# Stage 2: Rust compiles backend binary with frontend/dist embedded
# Stage 3: Slim Debian Bookworm runtime (~30–40 MB) exposing port 8080 & /data

# -----------------------------------------------------------------------------
# Stage 1: Frontend Build
# -----------------------------------------------------------------------------
FROM node:22-bookworm-slim AS frontend-builder
WORKDIR /src/frontend

COPY frontend/package.json frontend/package-lock.json* ./
RUN if [ -f package-lock.json ]; then npm ci --no-audit --no-fund; else npm install --no-audit --no-fund; fi

COPY frontend/ ./
RUN npm run build

# -----------------------------------------------------------------------------
# Stage 2: Backend Build (embeds ../frontend/dist via --features embed-frontend)
# -----------------------------------------------------------------------------
FROM rust:1-bookworm AS backend-builder
WORKDIR /src

# Place built frontend at /src/frontend/dist so rust-embed finds ../frontend/dist
COPY --from=frontend-builder /src/frontend/dist /src/frontend/dist

COPY backend/ /src/backend/
WORKDIR /src/backend

RUN cargo build --release --features embed-frontend \
    && strip /src/backend/target/release/novel-factory

# -----------------------------------------------------------------------------
# Stage 3: Minimal Runtime Image
# -----------------------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 1000 novelfactory \
    && useradd --uid 1000 --gid 1000 --create-home --shell /bin/sh novelfactory \
    && mkdir -p /data /opt/novel-factory/config-templates \
    && chown -R novelfactory:novelfactory /data /opt/novel-factory

COPY --from=backend-builder /src/backend/target/release/novel-factory /usr/local/bin/novel-factory
COPY config-templates/ /opt/novel-factory/config-templates/
COPY deploy/entrypoint.sh /usr/local/bin/entrypoint.sh

RUN chmod +x /usr/local/bin/novel-factory /usr/local/bin/entrypoint.sh

ENV NOVEL_FACTORY_DATA_DIR=/data \
    NOVEL_FACTORY_HOST=0.0.0.0 \
    NOVEL_FACTORY_PORT=8080 \
    NOVEL_FACTORY_BIND=0.0.0.0:8080 \
    NOVEL_FACTORY_CONFIG_SEED_DIR=/opt/novel-factory/config-templates \
    RUST_LOG=info

EXPOSE 8080
VOLUME ["/data"]

USER novelfactory

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${NOVEL_FACTORY_PORT:-8080}/api/v1/health" || exit 1

ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["/usr/local/bin/novel-factory"]
