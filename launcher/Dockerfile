# Multi-stage reproducible build for Blox2007 Launcher (Windows x86_64 + Linux x86_64).
# Usage:
#   docker build --output storage/app/install/ launcher/
#   docker build --target test launcher/

FROM debian:bookworm-slim AS builder-win
RUN apt-get update && apt-get install -y --no-install-recommends \
        g++-mingw-w64-x86-64-posix \
        binutils-mingw-w64-x86-64 \
        make \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
ARG DEFAULT_BASE_URL=""
RUN make -j"$(nproc)" windows DEFAULT_BASE_URL="$DEFAULT_BASE_URL"

FROM debian:bookworm-slim AS builder-linux
RUN apt-get update && apt-get install -y --no-install-recommends \
        g++ \
        make \
        pkg-config \
        libcurl4-openssl-dev \
        libx11-dev \
        libxft-dev \
        libxext-dev \
        libxrender-dev \
        libfontconfig1-dev \
        zlib1g-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
ARG DEFAULT_BASE_URL=""
RUN make -j"$(nproc)" linux DEFAULT_BASE_URL="$DEFAULT_BASE_URL"

FROM builder-linux AS test
RUN make -j"$(nproc)" test

FROM scratch AS export
COPY --from=builder-win /src/build/Blox2007Launcher.exe /Blox2007Launcher.exe
COPY --from=builder-linux /src/build/blox2007-launcher /blox2007-launcher
