# The supersonic command-line tool, built from this repository, set up to
# run as an artist's origin. Build from the repository root:
#
#   docker build -f deploy/Dockerfile -t supersonic .
#
# Built on Debian 12, so the binary also runs on any distribution with
# glibc 2.36 or newer (Debian 12+, Ubuntu 24.04+) when copied out:
#
#   docker create --name tmp supersonic && docker cp tmp:/usr/local/bin/supersonic . && docker rm tmp

FROM docker.io/library/debian:12 AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl build-essential \
    && rm -rf /var/lib/apt/lists/*
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain none
ENV PATH=/root/.cargo/bin:$PATH
WORKDIR /src
COPY . .
# rustup installs the toolchain rust-toolchain.toml pins.
RUN cargo build --release --locked -p supersonic-cli \
    && strip target/release/supersonic

FROM docker.io/library/debian:12-slim
RUN useradd --system --home-dir /var/lib/supersonic --create-home --shell /usr/sbin/nologin supersonic
COPY --from=build /src/target/release/supersonic /usr/local/bin/supersonic
USER supersonic
VOLUME /var/lib/supersonic
# QUIC: one UDP port. Publish it with the same number outside:
#   docker run -d --name origin -p 47800:47800/udp -v supersonic:/var/lib/supersonic \
#     supersonic origin --public-address <the server's public IP>:47800
# The pairing code is in `docker logs origin`; for a new one:
#   docker kill -s USR1 origin
EXPOSE 47800/udp
STOPSIGNAL SIGTERM
ENTRYPOINT ["supersonic", "--data-dir", "/var/lib/supersonic", "--port", "47800", "--key-rotation-days", "0"]
CMD ["origin"]
