import os
import shutil
import sys

from silo import Component, InvalidConfiguration, Package, SiloPackage
from silo.enums import Architecture, Platform

TOOL_DIR = "src/panfrost/glassdeck"
PROGRAM = "glassdeck-shaderc.exe"
NATIVE_FILE = """[binaries]
c = 'x86_64-w64-mingw32-clang'
cpp = 'x86_64-w64-mingw32-clang++'
ar = 'llvm-ar'
strip = 'llvm-strip'

[built-in options]
# Mesa relies on structs packed as GCC packs them on Linux
c_args = ['-mno-ms-bitfields']
cpp_args = ['-mno-ms-bitfields']
c_link_args = ['-static']
cpp_link_args = ['-static']
"""
# The same as the Dockerfile's
DISABLED = (
    "gles1", "gles2", "egl", "gbm", "glx", "glvnd", "llvm", "shader-cache", "zstd", "zlib", "expat",
    "xmlconfig", "libunwind", "valgrind",
)
OPTIONS = (
    # Mesa's assertions and NIR validation stay on
    "--buildtype=debug", "-Doptimization=2", "-Db_ndebug=false", "-Ddefault_library=static",
    "-Dtools=panfrost", "-Dpanfrost-rust=false", "-Dpanfrost-disassemble=true", "-Dgallium-drivers=",
    "-Dvulkan-drivers=", "-Dplatforms=", "-Dopengl=false",
    *(f"-D{option}=disabled" for option in DISABLED),
)


class GlassdeckShaderc(SiloPackage):
    """glassdeck-shaderc and the Mesa libraries it links, for Windows."""

    name = "glassdeck-shaderc"
    version = "1.0.0"
    platforms = (Platform.Windows,)
    # Built by llvm-mingw, whatever the profile's compiler is, and always the same way
    ignore_settings = ("compiler", "build_type", "runtime", "cppstd", "libcxx")

    def source(self, src):
        src.fetch(
            "https://archive.mesa3d.org/mesa-26.3.1.tar.xz",
            sha256="4e4e438eac7b840a9383988cbb7c08dad8041da544b9319fc26d319fa7348961",
        )

    def patch(self, src):
        src.apply("pin-bifrost-textures.patch")
        src.apply("fuse-bifrost-shifts.patch")
        src.apply("schedule-bifrost-long-chains.patch")
        src.apply("shorten-bifrost-square-roots.patch")
        src.apply("pair-bifrost-instructions.patch")
        src.apply("unused-unix-headers.patch")
        # Without a driver, Mesa only builds NIR's headers, so this turns on the rest of NIR
        src.replace("meson.build", "with_gfx_compute = [\n", "with_gfx_compute = [true,\n")
        panfrost = src.root / "src/panfrost/meson.build"
        with panfrost.open("a", encoding="utf-8", newline="\n") as file:
            file.write("subdir('glassdeck')\n")
        tool = src.root / TOOL_DIR
        tool.mkdir()
        for file in ("meson.build", "glassdeck_shaderc.c"):
            shutil.copy2(src.recipe_dir / file, tool / file)

    def deps(self):
        self.tool("llvm-mingw@20261117")
        self.tool("mesa-python@1.0")
        self.tool("meson@1")

    def validate(self):
        if self.profile.settings.arch != Architecture.X86_64:
            raise InvalidConfiguration("glassdeck-shaderc is only built for x86_64")

    def _meson(self, *arguments):
        tools = self.context.tool_packages
        modules = os.pathsep.join(str(tools[name]) for name in ("meson", "mesa-python"))
        command = [sys.executable, "-m", "mesonbuild.mesonmain", *arguments]
        self.run(command, env={"PYTHONPATH": modules})

    def build(self):
        native_file = self.context.generated_dir / "llvm-mingw.ini"
        native_file.parent.mkdir(parents=True, exist_ok=True)
        native_file.write_text(NATIVE_FILE, encoding="utf-8", newline="\n")
        self._meson(
            "setup", self.build_dir, self.source_dir, "--native-file", native_file,
            "--wrap-mode=nodownload", *OPTIONS,
        )
        self._meson("compile", "-C", self.build_dir, "-j", "8", f"{TOOL_DIR}/glassdeck-shaderc")
        bin_dir = self.install_dir / "bin"
        bin_dir.mkdir(parents=True, exist_ok=True)
        self.run(["llvm-strip", "-o", bin_dir / PROGRAM, self.build_dir / TOOL_DIR / PROGRAM])

    def package(self):
        licenses = ["docs/license.rst", "licenses/MIT"]
        return Package(components=[Component(self.name, executables=[f"bin/{PROGRAM}"])], licenses=licenses)
