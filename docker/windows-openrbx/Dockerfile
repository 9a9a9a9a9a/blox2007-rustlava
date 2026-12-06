FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    clang \
    cmake \
    curl \
    git \
    lld \
    llvm \
    ninja-build \
    perl \
    tar \
    unzip \
    zip \
    && rm -rf /var/lib/apt/lists/*

ARG XWIN_VERSION=0.10.0
RUN curl -fsSL "https://github.com/Jake-Shadle/xwin/releases/download/${XWIN_VERSION}/xwin-${XWIN_VERSION}-x86_64-unknown-linux-musl.tar.gz" \
    | tar -xz --strip-components=1 -C /usr/local/bin "xwin-${XWIN_VERSION}-x86_64-unknown-linux-musl/xwin"

RUN xwin --accept-license splat --output /xwin

RUN apt-get update && apt-get install -y --no-install-recommends \
    clang-20 \
    lld-20 \
    llvm-20 \
    && rm -rf /var/lib/apt/lists/* \
    && ln -sf /usr/bin/clang-20 /usr/local/bin/clang-cl \
    && ln -sf /usr/bin/lld-link-20 /usr/local/bin/lld-link \
    && ln -sf /usr/bin/llvm-lib-20 /usr/local/bin/llvm-lib \
    && ln -sf /usr/bin/llvm-rc-20 /usr/local/bin/llvm-rc \
    && ln -sf /usr/bin/llvm-mt-20 /usr/local/bin/llvm-mt \
    && touch /tmp/empty.c \
    && /usr/local/bin/clang-cl --target=x86_64-pc-windows-msvc /c /tmp/empty.c /Fo/tmp/empty.obj \
    && /usr/local/bin/llvm-lib /out:/xwin/crt/lib/x86_64/clang_rt.builtins-x86_64.lib /tmp/empty.obj \
    && rm -f /tmp/empty.c /tmp/empty.obj

RUN apt-get update && apt-get install -y --no-install-recommends \
    libglib2.0-0t64 \
    liburing2 \
    && rm -rf /var/lib/apt/lists/* \
    && ln -sf GLU.h /xwin/sdk/include/um/gl/glu.h

COPY win64-clang-cl.cmake /xwin/win64-clang-cl.cmake

ENV INCLUDE="/xwin/crt/include;/xwin/sdk/include/ucrt;/xwin/sdk/include/um;/xwin/sdk/include/shared;/xwin/sdk/include/winrt;/xwin/sdk/include/cppwinrt"
ENV LIB="/xwin/crt/lib/x86_64;/xwin/sdk/lib/ucrt/x86_64;/xwin/sdk/lib/um/x86_64"

RUN ln -sf msvcprt.lib /xwin/crt/lib/x86_64/MSVCPRT.LIB \
    && ln -sf msvcrt.lib /xwin/crt/lib/x86_64/MSVCRT.LIB \
    && ln -sf oldnames.lib /xwin/crt/lib/x86_64/OLDNAMES.LIB

WORKDIR /src
