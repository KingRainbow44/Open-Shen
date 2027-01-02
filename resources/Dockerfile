# syntax=docker/dockerfile:1
FROM rust:1.100-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# target/ is a cache mount, so the binaries are copied out in the same step.
# Two jobs, and `open-shen` links alone: more needs more memory than a GitHub runner has.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --workspace --bin open-shen --jobs 2 \
 && cargo build --release --locked --workspace --bins --jobs 2 \
 && mkdir /out \
 && find target/release -maxdepth 1 -type f -perm -u+x -name 'open-shen*' -exec cp {} /out/ \;

FROM debian:trixie-slim AS runtime
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --create-home open-shen \
 && mkdir -p /data /run/open-shen /etc/open-shen /admin-tls \
 && chown open-shen /data /run/open-shen /admin-tls
COPY --from=build /src/resources/keys/ /usr/share/open-shen/keys/
USER open-shen
WORKDIR /data
ENV OPEN_SHEN_CONFIG=/etc/open-shen/open-shen.toml \
    OPEN_SHEN__CRYPTO__KEYS_DIR=/usr/share/open-shen/keys

FROM runtime AS sdk
COPY --from=build /out/open-shen-sdk /usr/local/bin/
ENTRYPOINT ["open-shen-sdk"]

FROM runtime AS dispatch
COPY --from=build /out/open-shen-dispatch /usr/local/bin/
ENTRYPOINT ["open-shen-dispatch"]

FROM runtime AS node
COPY --from=build /out/open-shen-node /usr/local/bin/
ENTRYPOINT ["open-shen-node"]

FROM runtime AS dbgate
COPY --from=build /out/open-shen-dbgate /usr/local/bin/
ENTRYPOINT ["open-shen-dbgate"]

FROM runtime AS game
COPY --from=build /out/open-shen-game /usr/local/bin/
ENTRYPOINT ["open-shen-game"]

FROM runtime AS gate
COPY --from=build /out/open-shen-gate /usr/local/bin/
ENTRYPOINT ["open-shen-gate"]

FROM runtime AS multi
COPY --from=build /out/open-shen-multi /usr/local/bin/
ENTRYPOINT ["open-shen-multi"]

FROM runtime AS admin
COPY --from=build /out/open-shen-admin /usr/local/bin/
ENTRYPOINT ["open-shen-admin"]

FROM runtime AS cli
COPY --from=build /out/open-shen-cli /usr/local/bin/
ENTRYPOINT ["open-shen-cli"]

# Last, so a build without --target still gets every binary.
FROM runtime AS bin
COPY --from=build /out/ /usr/local/bin/
