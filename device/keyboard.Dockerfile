# Builds Glassdeck's keyboard programs against glibc 2.36, the stock keyboard's (Debian bookworm, as
# Keyglass does). Used by device/keyboard-build.sh.
FROM debian:bookworm

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl git cmake make pkg-config gcc g++ libc6-dev \
      gcc-aarch64-linux-gnu g++-aarch64-linux-gnu libc6-dev-arm64-cross \
 && rm -rf /var/lib/apt/lists/*

# Rockchip MPP to link against. The keyboard loads its own copy at run time.
ARG MPP_COMMIT=9b56348cc61393c84662e6d6dd78feae67773a36
RUN git init -q /tmp/mpp \
 && git -C /tmp/mpp fetch -q --depth 1 https://github.com/nyanmisaka/mpp.git $MPP_COMMIT \
 && git -C /tmp/mpp checkout -q FETCH_HEAD \
 && cmake -S /tmp/mpp -B /tmp/mpp/out -DCMAKE_BUILD_TYPE=Release -DBUILD_TEST=OFF \
      -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=aarch64 \
      -DCMAKE_C_COMPILER=aarch64-linux-gnu-gcc -DCMAKE_CXX_COMPILER=aarch64-linux-gnu-g++ \
      -DCMAKE_INSTALL_PREFIX=/usr/local \
 && cmake --build /tmp/mpp/out -j"$(nproc)" \
 && DESTDIR=/sysroot cmake --install /tmp/mpp/out \
 && rm -rf /tmp/mpp

ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
ARG RUST_VERSION=1.100.0
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain $RUST_VERSION \
      --target aarch64-unknown-linux-gnu --no-modify-path

ENV CARGO_TARGET_DIR=/target \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc \
    CXX_aarch64_unknown_linux_gnu=aarch64-linux-gnu-g++ \
    PKG_CONFIG_ALLOW_CROSS=1 \
    PKG_CONFIG_SYSROOT_DIR=/sysroot \
    PKG_CONFIG_LIBDIR=/sysroot/usr/local/lib/pkgconfig \
    CXXSTDLIB_aarch64_unknown_linux_gnu=static=stdc++ \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-L native=/usr/lib/gcc-cross/aarch64-linux-gnu/12"
