import shutil

from silo import Component, Package, SiloPackage
from silo.enums import Platform


class GlassdeckSlangc(SiloPackage):
    """Slang's command-line compiler, for glassdeck-shaderc. It runs with the Slang libraries build.py
    copies beside it."""

    name = "glassdeck-slangc"
    version = "1.0.0"

    def source(self, src):
        src.empty()

    def deps(self):
        self.dep("slang@2025.9.2")

    def build(self):
        suffix = ".exe" if self.profile.settings.os == Platform.Windows else ""
        bin_dir = self.install_dir / "bin"
        bin_dir.mkdir(parents=True, exist_ok=True)
        shutil.copy2(self.context.dependency_packages["slang"] / "bin" / f"slangc{suffix}", bin_dir)

    def package(self):
        return Package(components=[Component(self.name, content=["bin"])])
