# ssx3-signal, the online mod's signalling server, as a container
# (docs/signal-server.md): built from the repository's root,
#   docker build -f tools/signal/Dockerfile -t ssx3-signal .
# The build context is Cargo.toml, Cargo.lock and crates/ alone
# (.dockerignore): no game data, ISOs or build output.

FROM rust:1.96-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p ssx3-online --features server --bin ssx3-signal

FROM debian:bookworm-slim
COPY --from=build /src/target/release/ssx3-signal /usr/local/bin/ssx3-signal
# No root: the server needs nothing but its port.
USER 65532:65532
EXPOSE 3536
ENTRYPOINT ["ssx3-signal"]
CMD ["0.0.0.0:3536"]
