# Built on the Docker host (CT 102): docker build -t sticky-server:latest .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/sticky-server /usr/local/bin/sticky-server
ENV STICKY_DATA=/data STICKY_PORT=8096
VOLUME ["/data"]
EXPOSE 8096
CMD ["sticky-server"]
