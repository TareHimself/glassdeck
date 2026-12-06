# murrine

Murrine is our own driver for the keyboard's Mali-G52 GPU. It works through ARM's kernel driver (kbase) on `/dev/mali0`, and fills in the GPU's jobs and descriptors the way Mesa's Panfrost and PanVK code does. glassdeck-gpu uses it for canvases, image backgrounds, key effects and the widgets on the key layer, which is everything the GPU draws for the display. On the host, glassdeck-slang reads each piece of compiled code with it, to check the driver can run the code before it goes in a `.board`. murrine-test runs its checks on the keyboard.

It's made for this one board. It uses kbase's Job Manager interface at version 11.47, from Rockchip's kernel, and refuses any other version or any GPU but a Mali-G52 r1. It draws into one target at a time, with no depth or stencil, and each pass clears an area and draws into it without changing anything outside. Finished work signals a sync file, so the display can wait on the GPU instead of the CPU. The parts that open the GPU only build on Linux. Descriptor packing and reading compiled programs build anywhere, which is how the host and the tests use them.

Murrine only opens `/dev/mali0`. It never writes the GPU's clock or voltage settings, or anything else in sysfs.

## Shader code

Murrine doesn't compile shaders. Its code comes from [glassdeck-shaderc](../../native/glassdeck-shaderc/README.md), which runs Mesa 26.3.1's Bifrost compiler with a few patches of ours. The files it writes, and the ABI that `pipeline` and `draw` follow, are in its [ABI.md](../../native/glassdeck-shaderc/ABI.md). Change the tool, Murrine and ABI.md together.

Our own shaders (`widgets` and `image`, plus `triangle` and `textured`, which only the tests use) are compiled in Docker by `sh native/glassdeck-shaderc/run.sh`, and the output is committed in `native/glassdeck-shaderc/compiled/`. Canvases and shader key effects are compiled on the host when their `.board` is built, by the Windows build of glassdeck-shaderc in `target/native`, and the code goes in the board.

Murrine refuses code that wasn't compiled for this GPU (GPU_ID `0x74021000`). glassdeck-package refuses a board's Murrine code from any other compiler version (`MURRINE_CODE`), so boards have to be built again after the compiler changes.

## Descriptors

`src/v7.rs` and `tests/v7/readers.rs` are generated from Mesa's `v7.xml` in `genxml/mesa-26.3.1`. Don't edit them by hand. `generate.py` writes them again, or fails with `--check` if they're out of date. It needs `rustfmt`.

```sh
python -I crates/murrine/genxml/generate.py [--check]
```

After changing `v7.xml` or the scripts in `genxml/`, write `tests/v7/golden.txt` again from Mesa's own packing code. `golden.py` runs that code in Docker with no network:

```sh
curl -O https://archive.mesa3d.org/mesa-26.3.1.tar.xz
python -I crates/murrine/genxml/golden.py mesa-26.3.1.tar.xz
```

## Testing

```sh
cargo test -p murrine
```

These need no GPU and run on any system. `tests/v7` packs every descriptor and compares the bytes with what Mesa packed for `golden.txt`, and the unit tests check the jobs and descriptors Murrine fills in. `golden.py` can also write a much bigger random set of cases, which isn't committed, and the tests read it from the full path in `MURRINE_GOLDEN`.

```sh
python -I crates/murrine/genxml/golden.py mesa-26.3.1.tar.xz --random 2000 --out <file>
MURRINE_GOLDEN=<full path to file> cargo test --release -p murrine --test v7
```

On the keyboard, murrine-test draws off-screen and compares its pictures with the ones ARM's driver and the PC draw. Its package runs it as `nobody` in group `video`, with no capabilities and a 30 s limit, and murrine-test refuses to touch the GPU if it's run any other way. Build and run it from the repo root in Git Bash or WSL:

```sh
sh device/keyboard-build.sh murrine-test
sh native/glassdeck-shaderc/canvases.sh --test-data
sh device/build-packages.sh
cargo run -p glassdeck -- keyboard murrine-test
```

`keyboard-build.sh` needs Rockchip MPP fetched once with `--fetch-mpp`, as for the receiver. The `canvases.sh` step is optional and Windows only. It adds the canvases and the PC's frames of them, and needs the Docker image that `run.sh` builds. The last step installs the package, waits for the report, and saves it to `murrine-test.txt`, which must not exist yet.

## Licences

Parts of `src/` follow, and may be adapted from, Mesa 26.3.1, under `LICENSE.mesa`, which lists the files. `genxml/mesa-26.3.1/v7.xml` is an unmodified copy from Mesa, under its own licence in `genxml/mesa-26.3.1/LICENSE`, and `src/v7.rs` and `tests/v7` are generated from it. The counter names and places in `src/counters.rs` are from Arm's libGPUCounters, under `LICENSE.libgpucounters`.

`src/abi.rs` and `src/counters.rs` follow ARM's kbase headers from Rockchip's kernel, under GPL-2.0 WITH Linux-syscall-note. `src/abi.rs` also has two definitions from Linux's `sync_file.h`, under GPL-1.0+ WITH Linux-syscall-note.
