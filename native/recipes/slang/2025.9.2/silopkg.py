import shutil
import zipfile

from silo import Component, InvalidConfiguration, Package, SharedLib, SiloPackage
from silo.enums import Architecture, Platform
from silo.source import download

KEPT_FOLDERS = ("include/", "lib/", "bin/")
RELEASES = "https://github.com/shader-slang/slang/releases/download"
# The release archive for each system, with its sha256
ARCHIVES = {
    (Platform.Windows, Architecture.X86_64): (
        "windows-x86_64",
        "1e52578e3b7bb545363df35c9f9d382345511389d3b9c6d3b5ee05eecc34a31d",
    ),
    (Platform.Windows, Architecture.ARM64): (
        "windows-aarch64",
        "921a0dcb7f14c1c97ad8790f59ee653d823c98b8dfe1fb1c44ca0944dffb4fbc",
    ),
    (Platform.Linux, Architecture.X86_64): (
        "linux-x86_64",
        "913d0aa96902b439172074aceb411ea685af0aa6e5c7474c28c3a5654881d82c",
    ),
    (Platform.Linux, Architecture.ARM64): (
        "linux-aarch64",
        "77ce1197b00cbea6a58850a0fdb5de7e6db428ba95ded2a41bd426463feac347",
    ),
    (Platform.Darwin, Architecture.X86_64): (
        "macos-x86_64",
        "4e37959372b34c572a9d695b76dfa3625aacd379afbe0b624811ce3739b26252",
    ),
    (Platform.Darwin, Architecture.ARM64): (
        "macos-aarch64",
        "ecbb75223cb30a41891f70508834eaf1db8fe2e4458bc7740b7f1322db9a1a1a",
    ),
}
# The folder, file pattern and linked library name of the shared libraries on each system
LIBRARIES = {
    Platform.Windows: ("bin", "*.dll", "slang.dll"),
    Platform.Linux: ("lib", "*.so", "libslang.so"),
    Platform.Darwin: ("lib", "*.dylib", "libslang.dylib"),
}
# Projects built into the release's libraries, whose licences the release leaves out: their folder in
# Slang's external/ (LLVM is slang-llvm's), and their licence at the commit this release pins, with its sha256
BUILT_IN = (
    ("glslang", "https://raw.githubusercontent.com/KhronosGroup/glslang/8b822ee8ac2c3e52926820f46ad858532a895951/LICENSE.txt", "adb783e734e906d1f46db5df29991dbde84bdb0ceab502ac2febb44fe3c2b5f4"),
    ("spirv-tools", "https://raw.githubusercontent.com/KhronosGroup/SPIRV-Tools/898ed77be18c99418f983ea220be91a926e6e26e/LICENSE", "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"),
    ("spirv-headers", "https://raw.githubusercontent.com/KhronosGroup/SPIRV-Headers/bab63ff679c41eb75fc67dac76e1dc44426101e1/LICENSE", "ff04ae7e6a468587fe59434fee2e67c0e2a749b592c794b764ff80f30b94a084"),
    ("lz4", "https://raw.githubusercontent.com/lz4/lz4/039ab4696526378ec0d111058b48305964284bf2/lib/LICENSE", "8b58c446121a109ccf32edc094bba3010a3d85e4ee3702950db55e4d3e87736c"),
    ("miniz", "https://raw.githubusercontent.com/richgel999/miniz/18795fa61e590521381ba9e1fa4a4ab362b095f6/LICENSE", "0115478d567121238cf6cc1c0c361926cf07a49d9e4c9e66da97fac6a01646b3"),
    ("unordered_dense", "https://raw.githubusercontent.com/martinus/unordered_dense/fd80dad6285286db5be6d2588cc7ddb624db7e5a/LICENSE", "4f5a62734899ec0ba85d3e8264a7ed1fcb4bcb8f0b4359c0afd627b6314ae599"),
    ("vulkan", "https://raw.githubusercontent.com/KhronosGroup/Vulkan-Headers/39f924b810e561fd86b2558b6711ca68d4363f68/LICENSE.md", "ac24e5ea920e4318e4d02c4086ae51f53cfb03feed06c18df1019e7ada1ec7bc"),
    ("slang-rhi", "https://raw.githubusercontent.com/shader-slang/slang-rhi/00de1d7c04d64f7cac99ce0780e492c8c67ebd0b/LICENSE", "b738d98b7725414b534c119ac66126876b8cbd40aa8ae48210db190714b81670"),
    ("llvm", "https://raw.githubusercontent.com/llvm/llvm-project/llvmorg-17.0.6/llvm/LICENSE.TXT", "8d85c1057d742e597985c7d4e6320b015a9139385cff4cbae06ffc0ebe89afee"),
)


class Slang(SiloPackage):
    """Slang as upstream's prebuilt release. Nothing is compiled."""

    name = "slang"
    version = "2025.9.2"
    platforms = (Platform.Windows, Platform.Linux, Platform.Darwin)

    @property
    def system(self) -> tuple[Platform, Architecture]:
        return self.profile.settings.os, self.profile.settings.arch

    @property
    def archive_url(self) -> str:
        name, _ = ARCHIVES[self.system]
        return f"{RELEASES}/v{self.version}/slang-{self.version}-{name}.zip"

    @property
    def licenses(self) -> list[str]:
        return ["LICENSE", *(f"built-in/{folder}/{url.rsplit('/', 1)[-1]}" for folder, url, _ in BUILT_IN)]

    def source(self, src):
        # src.fetch cannot unpack a zip archive, so build() downloads it
        src.empty()

    def patch(self, src):
        with zipfile.ZipFile(download(self.archive_url, ARCHIVES[self.system][1])) as release:
            release.extract("LICENSE", src.root)
        for (_, url, sha256), path in zip(BUILT_IN, self.licenses[1:], strict=True):
            (src.root / path).parent.mkdir(parents=True)
            shutil.copy2(download(url, sha256), src.root / path)

    def validate(self):
        if self.system not in ARCHIVES:
            raise InvalidConfiguration(f"slang {self.version} has no release archive listed here")

    def build(self):
        with zipfile.ZipFile(download(self.archive_url, ARCHIVES[self.system][1])) as release:
            kept = [file for file in release.namelist() if file.startswith(KEPT_FOLDERS)]
            release.extractall(self.install_dir, kept)

    def package(self):
        folder, pattern, linked = LIBRARIES[self.profile.settings.os]
        compiler = Component("slang", headers=["include"], shared_libs=["slang"])
        suffix = ".exe" if self.profile.settings.os == Platform.Windows else ""
        # Slang's language server, which the desktop app's editor runs for canvas.slang
        language_server = Component("slangd", executables=[f"bin/slangd{suffix}"])
        command_line = Component("slangc", executables=[f"bin/slangc{suffix}"])
        # Loaded by slang when it runs, never linked. They only have to ship with it.
        runtime = Component("runtime")
        for library in sorted((self.install_dir / folder).glob(pattern)):
            if library.name != linked:
                runtime.shared_libs.append(SharedLib(f"{folder}/{library.name}"))
        return Package(components=[compiler, runtime, language_server, command_line], licenses=self.licenses)
