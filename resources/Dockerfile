# syntax=docker/dockerfile:1
FROM rust:1.100-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# target/ is a cache mount, so the binaries are copied out in the same step.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --workspace --bins \
 && mkdir /out \
 && find target/release -maxdepth 1 -type f -perm -u+x -name 'open-shen*' -exec cp {} /out/ \;

FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --create-home open-shen \
 && mkdir -p /data /run/open-shen /etc/open-shen /admin-tls \
 && chown open-shen /data /run/open-shen /admin-tls
COPY --from=build /out/ /usr/local/bin/
COPY --from=build /src/resources/keys/ /usr/share/open-shen/keys/
USER open-shen
WORKDIR /data
ENV OPEN_SHEN_CONFIG=/etc/open-shen/open-shen.toml \
    OPEN_SHEN__CRYPTO__KEYS_DIR=/usr/share/open-shen/keys
