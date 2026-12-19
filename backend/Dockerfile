FROM rust:1.100-slim-bookworm AS build
WORKDIR /src
COPY backend/Cargo.toml backend/Cargo.lock backend/build.rs ./
COPY backend/src ./src
COPY backend/migrations ./migrations
COPY backend/tests ./tests
RUN cargo build --release --locked

FROM debian:bookworm-slim
COPY --from=build /src/target/release/devflow-api /usr/local/bin/devflow-api
USER 10001:10001
EXPOSE 8000
CMD ["devflow-api"]
