from silo import Component, Package, SiloPackage
from silo.tools.pypi import PyPIInstall

REQUIREMENTS = ("mako==1.4.3", "markupsafe==3.0.4", "packaging==26.4", "pyyaml==6.0.4")


class MesaPython(SiloPackage):
    """The Python packages Mesa's build scripts import, from PyPI. Put it on PYTHONPATH."""

    name = "mesa-python"
    version = "1.0"
    ignore_settings = ("compiler", "build_type", "cppstd", "libcxx")

    def source(self, src):
        src.empty()

    def build(self):
        pypi = PyPIInstall(self)
        for requirement in REQUIREMENTS:
            pypi.install(requirement)

    def package(self):
        return Package(components=[Component(self.name, content=["."])])
