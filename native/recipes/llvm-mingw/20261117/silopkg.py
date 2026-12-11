import shutil
import zipfile

from silo import Component, InvalidConfiguration, Package, SiloPackage
from silo.enums import Architecture, Platform
from silo.source import download

TARGET = "x86_64-w64-mingw32"
OTHER_TARGETS = ("aarch64-w64-mingw32", "arm64ec-w64-mingw32", "armv7-w64-mingw32", "i686-w64-mingw32")
RELEASE = "llvm-mingw-20261117-ucrt-x86_64"
URL = f"https://github.com/mstorsjo/llvm-mingw/releases/download/20261117/{RELEASE}.zip"
SHA256 = "4d002e330a0f703625aa5ccbc37e96f8f824413e163bfc7336774aabd2c3a412"
PROGRAMS = (f"{TARGET}-clang", f"{TARGET}-clang++", "llvm-ar", "llvm-strip")
# What a program it builds links in: LLVM's runtime libraries, the mingw-w64 runtime and winpthreads
LICENSES = (
    "LICENSE.TXT",
    f"{TARGET}/share/mingw32/COPYING.MinGW-w64-runtime.txt",
    f"{TARGET}/share/mingw32/COPYING.winpthreads.txt",
)


class LlvmMingw(SiloPackage):
    """Clang for MinGW, as upstream's prebuilt release. Nothing is compiled. Unlike Clang for MSVC, it
    can pack structs as GCC does on Linux (-mno-ms-bitfields), which Mesa's compiler relies on."""

    name = "llvm-mingw"
    version = "20261117"
    platforms = (Platform.Windows,)
    ignore_settings = ("compiler", "build_type", "cppstd", "libcxx")

    def source(self, src):
        # src.fetch cannot unpack a zip archive, so build() downloads it
        src.empty()

    def patch(self, src):
        with zipfile.ZipFile(download(URL, SHA256)) as release:
            for name in LICENSES:
                (src.root / name).parent.mkdir(parents=True, exist_ok=True)
                (src.root / name).write_bytes(release.read(f"{RELEASE}/{name}"))

    def validate(self):
        if self.profile.settings.arch != Architecture.X86_64:
            raise InvalidConfiguration(f"llvm-mingw {self.version} is only listed here for x86_64")

    def build(self):
        unpacked = self.build_dir / "unpacked"
        others = tuple(f"{RELEASE}/{target}/" for target in OTHER_TARGETS)
        with zipfile.ZipFile(download(URL, SHA256)) as release:
            kept = [file for file in release.namelist() if not file.startswith(others)]
            release.extractall(unpacked, kept)
        shutil.copytree(unpacked / RELEASE, self.install_dir, dirs_exist_ok=True)
        shutil.rmtree(unpacked)

    def package(self):
        executables = [f"bin/{program}.exe" for program in PROGRAMS]
        return Package(components=[Component(self.name, executables=executables, content=["."])], licenses=list(LICENSES))
