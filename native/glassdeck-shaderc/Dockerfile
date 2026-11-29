# glassdeck-shaderc, the Mesa libraries it links, and the Slang release in native/recipes/slang.
# Used by native/glassdeck-shaderc/run.sh. Without a driver, Mesa only builds NIR's headers, so the
# with_gfx_compute edit turns on the rest of NIR.
FROM debian:13@sha256:913f6706df59a68922d1dd08f78c2476560a8d367897200a6005b00e5f67c2d5 AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      bison flex g++ gcc libc6-dev meson ninja-build patch pkg-config \
      python3-mako python3-packaging python3-yaml unzip xz-utils \
 && rm -rf /var/lib/apt/lists/*

ADD --checksum=sha256:913d0aa96902b439172074aceb411ea685af0aa6e5c7474c28c3a5654881d82c \
    https://github.com/shader-slang/slang/releases/download/v2025.9.2/slang-2025.9.2-linux-x86_64.zip /slang.zip
RUN unzip -q /slang.zip bin/slangc lib/libslang.so lib/libslang-glslang.so LICENSE -d /slang

ADD --checksum=sha256:4e4e438eac7b840a9383988cbb7c08dad8041da544b9319fc26d319fa7348961 \
    https://archive.mesa3d.org/mesa-26.3.1.tar.xz /mesa.tar.xz
COPY meson.build /mesa/src/panfrost/glassdeck/
COPY pin-bifrost-textures.patch /
RUN tar -xf /mesa.tar.xz -C /mesa --strip-components=1 \
 && patch -d /mesa -p1 --fuzz=0 < /pin-bifrost-textures.patch \
 && echo "subdir('glassdeck')" >> /mesa/src/panfrost/meson.build \
 && sed -i 's/^with_gfx_compute = \[$/with_gfx_compute = [true,/' /mesa/meson.build \
 && grep -q '^with_gfx_compute = \[true,$' /mesa/meson.build \
 && touch /mesa/src/panfrost/glassdeck/glassdeck_shaderc.c \
 && meson setup /build /mesa --wrap-mode=nodownload \
      --buildtype=debug -Doptimization=2 -Db_ndebug=false \
      -Dtools=panfrost -Dpanfrost-rust=false -Dpanfrost-disassemble=true \
      -Dgallium-drivers= -Dvulkan-drivers= -Dplatforms= -Dopengl=false \
      -Dgles1=disabled -Dgles2=disabled -Degl=disabled -Dgbm=disabled -Dglx=disabled \
      -Dglvnd=disabled -Dllvm=disabled -Dshader-cache=disabled -Dzstd=disabled -Dzlib=disabled \
      -Dexpat=disabled -Dxmlconfig=disabled -Dlibunwind=disabled -Dvalgrind=disabled

COPY glassdeck_shaderc.c /mesa/src/panfrost/glassdeck/
RUN ninja -C /build -j 10 src/panfrost/glassdeck/glassdeck-shaderc \
 && strip -o /glassdeck-shaderc /build/src/panfrost/glassdeck/glassdeck-shaderc

FROM debian:13@sha256:913f6706df59a68922d1dd08f78c2476560a8d367897200a6005b00e5f67c2d5
RUN apt-get update \
 && apt-get install -y --no-install-recommends libstdc++6 \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /slang /opt/slang
COPY --from=build /mesa/docs/license.rst /mesa/licenses/MIT /usr/share/doc/mesa/
COPY --from=build /glassdeck-shaderc /usr/local/bin/
COPY build-shaders.sh /usr/local/bin/build-shaders
ENV PATH=/opt/slang/bin:$PATH
