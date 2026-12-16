# syntax=docker/dockerfile:1

FROM rust:1-bookworm AS builder
WORKDIR /src

# Copy only the actual source tree; the repository may contain local screenshots or backups.
COPY Cargo.toml Cargo.lock build.rs LICENSE README.md README.fr.md CHANGELOG.md CHANGELOG.fr.md ./
COPY src ./src
COPY web ./web
COPY packaging ./packaging
COPY docs ./docs

# headless_chrome generates CDP bindings with rustfmt during its build.
RUN rustup component add rustfmt \
    && cargo build --release --locked --no-default-features

FROM debian:bookworm-slim AS runtime
LABEL org.opencontainers.image.source="https://github.com/Print-lab/PrintSearch"
ENV DEBIAN_FRONTEND=noninteractive \
    HOME=/home/printsearch \
    XDG_CONFIG_HOME=/var/lib/printsearch/config \
    XDG_DATA_HOME=/var/lib/printsearch/data \
    PRINTSEARCH_BIND=0.0.0.0 \
    PRINTSEARCH_ALLOWED_HOSTS="localhost,127.0.0.1,[::1],@lan" \
    PRINTSEARCH_CHROMIUM_NO_SANDBOX=1

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates chromium fonts-liberation libgcc-s1 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system printsearch \
    && useradd --system --gid printsearch --create-home --home-dir /home/printsearch printsearch \
    && mkdir -p /var/lib/printsearch/config /var/lib/printsearch/data \
    && chown -R printsearch:printsearch /var/lib/printsearch /home/printsearch

COPY --from=builder /src/target/release/printsearch /usr/local/bin/printsearch

USER printsearch:printsearch
EXPOSE 8787
VOLUME ["/var/lib/printsearch"]

ENTRYPOINT ["/usr/local/bin/printsearch"]
CMD ["serve", "--no-tray", "--foreground"]
