FROM node:22-bookworm-slim AS web
WORKDIR /src
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend ./
ENV NEXT_TELEMETRY_DISABLED=1
RUN npm run build

FROM rust:1.100-slim-bookworm AS build
WORKDIR /src
COPY backend/Cargo.toml backend/Cargo.lock backend/build.rs ./
COPY backend/src ./src
COPY backend/migrations ./migrations
COPY backend/tests ./tests
RUN cargo build --release --locked

FROM debian:bookworm-slim
COPY --from=build /src/target/release/devflow-api /usr/local/bin/devflow-api
COPY --from=web /src/out /srv/web
ENV DEVFLOW_WEB_DIR=/srv/web
USER 10001:10001
EXPOSE 8000
CMD ["devflow-api"]
