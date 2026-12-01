# Built on the Docker host (CT 102) by deploy.sh. The build context holds server/ and the
# Windows app's src/parse.rs and src/repeat.rs, which the server shares.
FROM rust:1-bookworm AS build
WORKDIR /b
COPY src/parse.rs src/repeat.rs ./src/
COPY server/Cargo.toml server/Cargo.lock ./server/
COPY server/src ./server/src
WORKDIR /b/server
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=build /b/server/target/release/sticky-server /usr/local/bin/sticky-server
ENV STICKY_DATA=/data STICKY_PORT=8096
VOLUME ["/data"]
EXPOSE 8096
CMD ["sticky-server"]
