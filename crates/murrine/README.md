# murrine

Murrine is our own driver for the keyboard's Mali-G52 GPU. It works through ARM's kernel driver on `/dev/mali0`, and sets up the GPU's work the same way Mesa's Panfrost driver does. glassdeck-gpu uses it for everything the GPU draws for the display. On the PC, glassdeck-slang uses it to check that the driver can run a package's compiled code before it goes in a `.board`.

It's made for this one board, and stops with an error on any other GPU or kernel driver version. Only the parts that open the GPU need Linux, so glassdeck-slang and the tests can use the rest on the PC.

Murrine only opens `/dev/mali0`. It never writes the GPU's clock or voltage settings, or anything else in sysfs.

## Shader code

Murrine doesn't compile shaders. Its code comes from [glassdeck-shaderc](../../native/glassdeck-shaderc/README.md), and the ABI the two share is in [ABI.md](../../native/glassdeck-shaderc/ABI.md). Change the tool, Murrine and ABI.md together.

Our own shaders are compiled in Docker by `sh native/glassdeck-shaderc/run.sh`, and the output is committed in `native/glassdeck-shaderc/compiled/`. Canvases and shader key effects are compiled on the PC when their `.board` is built, so boards have to be built again after the compiler changes.

## Generated code

`src/v7.rs` and `tests/v7/readers.rs` are generated from Mesa's `v7.xml` in `genxml/mesa-26.3.1`, so don't edit them by hand. `generate.py` writes them again, or with `--check` fails if they're out of date. It needs `rustfmt`.

```sh
python -I crates/murrine/genxml/generate.py [--check]
```

After changing `v7.xml` or the scripts in `genxml/`, write `tests/v7/golden.txt` again from Mesa's own packing code. `golden.py` runs that code in Docker with no network.

```sh
curl -O https://archive.mesa3d.org/mesa-26.3.1.tar.xz
python -I crates/murrine/genxml/golden.py mesa-26.3.1.tar.xz
```

## Testing

```sh
cargo test -p murrine
```

These need no GPU and run on any system. They compare every descriptor Murrine packs with what Mesa packed for `golden.txt`.

For a fuller check, `golden.py` can write a much bigger random set of cases. It isn't committed, and the tests read it from the full path in `MURRINE_GOLDEN`.

```sh
python -I crates/murrine/genxml/golden.py mesa-26.3.1.tar.xz --random 2000 --out <file>
MURRINE_GOLDEN=<full path to file> cargo test --release -p murrine --test v7
```

On the keyboard, murrine-test draws off-screen and compares its pictures with the ones ARM's driver and the PC draw. Its package runs it as `nobody` in group `video`, with no capabilities and a 30 s limit, and murrine-test stops without touching the GPU if it's run any other way. Build and run it from the repo root in Git Bash or WSL.

```sh
sh device/keyboard-build.sh murrine-test
sh native/glassdeck-shaderc/canvases.sh --test-data
sh device/build-packages.sh
cargo run -p glassdeck -- keyboard murrine-test
```

`keyboard-build.sh` needs Rockchip MPP fetched once with `--fetch-mpp`, as for the receiver. The `canvases.sh` step is optional and Windows only. It adds the canvases and the PC's pictures of them, and needs the Docker image that `run.sh` builds. The last step installs the package, waits for the report, and saves it to `murrine-test.txt`, which must not exist yet.

## Licences

Parts of `src/` follow, and may be adapted from, Mesa 26.3.1, under `LICENSE.mesa`, which lists the files. `genxml/mesa-26.3.1/v7.xml` is an unmodified copy from Mesa, under its own licence in `genxml/mesa-26.3.1/LICENSE`, and `src/v7.rs` and `tests/v7` are generated from it. The counter names and places in `src/counters.rs` are from Arm's libGPUCounters, under `LICENSE.libgpucounters`.

`src/abi.rs` and `src/counters.rs` follow ARM's kbase headers from Rockchip's kernel, under GPL-2.0 WITH Linux-syscall-note. `src/abi.rs` also has two definitions from Linux's `sync_file.h`, under GPL-1.0+ WITH Linux-syscall-note.
