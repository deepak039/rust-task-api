# ---------- build stage ----------
FROM rust:1-slim AS builder
WORKDIR /app

# cache deps: copy manifests, build a dummy, then real source
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs \
    && cargo build --release --bin rust-task-api 2>/dev/null || true
RUN rm -rf src

COPY src ./src
COPY migrations ./migrations
RUN cargo build --release --bin rust-task-api

# ---------- runtime stage ----------
FROM debian:bookworm-slim
WORKDIR /app

# sqlite shared lib for the runtime
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates libsqlite3-0 \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/rust-task-api /usr/local/bin/rust-task-api

ENV DATABASE_URL=sqlite:///app/data/tasks.db?mode=rwc
RUN mkdir -p /app/data
VOLUME ["/app/data"]

EXPOSE 3000
CMD ["rust-task-api"]
