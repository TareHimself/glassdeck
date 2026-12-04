import shutil

from silo import Component, Package, SiloPackage
from silo.enums import Platform
from silo.tools.cmake import CMakeBuild, CMakeGenerator

# One static core per instruction set, by component name. Both export the same symbols, so each goes
# in its own wrapper. With invariance on (upstream's default) they encode the same bytes.
LIBRARIES = {"sse41": "astcenc-sse4.1-static", "avx2": "astcenc-avx2-static"}


class Astcenc(SiloPackage):
    """ARM's ASTC encoder, built as its static core library. Upstream installs only the CLI, so build() copies the results."""

    name = "astcenc"
    version = "5.7.1"

    def source(self, src):
        src.git("https://github.com/ARM-software/astc-encoder.git", commit="0affb51aaf0e0de3a8b038fa32487d59754a1eed")

    def deps(self):
        self.tool("cmake@4.3")

    def generate(self):
        toolchain = CMakeGenerator(self)
        toolchain.add_cache_bool("ASTCENC_ISA_SSE41", True)
        toolchain.add_cache_bool("ASTCENC_ISA_AVX2", True)
        toolchain.add_cache_bool("ASTCENC_CLI", False)
        toolchain.add_cache_bool("ASTCENC_UNITTEST", False)
        toolchain.add_cache_bool("ASTCENC_SHAREDLIB", False)
        toolchain.add_cache_bool("ASTCENC_WERROR", False)
        toolchain.generate()

    def build(self):
        cmake = CMakeBuild(self)
        cmake.configure()
        cmake.build()
        include = self.install_dir / "include"
        include.mkdir(parents=True, exist_ok=True)
        shutil.copy2(self.source_dir / "Source" / "astcenc.h", include / "astcenc.h")
        lib = self.install_dir / "lib"
        lib.mkdir(parents=True, exist_ok=True)
        for library in LIBRARIES.values():
            file = f"{library}.lib" if self.profile.settings.os is Platform.Windows else f"lib{library}.a"
            built = next(self.build_dir.rglob(file), None)
            if built is None:
                raise FileNotFoundError(f"astcenc's build made no {file}")
            shutil.copy2(built, lib / file)
        shutil.copy2(self.source_dir / "LICENSE.txt", self.install_dir / "LICENSE.txt")

    def package(self):
        components = [Component(name, headers=["include"], static_libs=[library]) for name, library in LIBRARIES.items()]
        return Package(components=components, licenses=["LICENSE.txt"])
