# glassdeck-shaderc

Compiles our own fixed shaders to Mali-G52 r1 (Bifrost v7) machine code for `murrine`, with Mesa 26.3.1's compiler. Developer-only: Mesa runs in Docker, and the output is committed. **`triangle`, `textured` and `widgets` all draw correctly on the keyboard.**

```sh
sh native/glassdeck-shaderc/run.sh          # shaders/*.slang -> compiled/
sh native/glassdeck-shaderc/run.sh --check  # fails if compiled/ is out of date
```

Run it from the repo root, after building the [native modules](../README.md#build). silo's `slangc` in `target/native` (or `GLASSDECK_NATIVE`) compiles Slang to SPIR-V on the PC. The `glassdeck-shaderc` image then compiles that with Mesa, with no network. Mesa and the base image are pinned by checksum, but the Debian packages aren't.

| File | What |
|---|---|
| `shaders/triangle.slang` | Reads vertices through a pointer in the root |
| `shaders/textured.slang` | Picks textures and samplers from the shared table, per draw and per quad |
| `shaders/image.slang` | Draws an image background over a whole buffer, a half turn round if asked |
| `shaders/widgets.slang` | Draws every kind of widget shape, read through pointers. [More below](#the-widget-shader) |
| `shaders/shared/widget_shading.slang` | Its maths, ported from `glassdeck-gpu`'s GLSL |
| `shaders/desktop/widgets.slang` | The same maths in desktop GL, for `glassdeck-gpu`'s tests. `run.sh` writes and checks its GLSL in `compiled/desktop` |
| `shaders/shared/widget_shape.slang` | What the widget painter gives its shader. `layout.py` writes its offsets, as compiled, to `compiled/layout.txt`, and `glassdeck-gpu`'s tests check its Rust structs against that |
| `glassdeck_shaderc.c` | `glassdeck-shaderc --vertex FILE.spv:ENTRY --fragment FILE.spv:ENTRY --out PREFIX` |
| `run.sh` | Runs `slangc`, then the container. Entry points are `vertexMain` and `fragmentMain` |
| `build-shaders.sh` | Runs `glassdeck-shaderc` on each SPIR-V pair, in the container |
| `pin-bifrost-textures.patch` | Keeps a texture read where it's safe, [below](#the-mesa-patches) |
| `fuse-bifrost-shifts.patch`, `schedule-bifrost-long-chains.patch` | Make faster code, also below |
| `pair-bifrost-instructions.patch`, `iadd-on-bifrost-fma.patch` | The same |
| `unused-unix-headers.patch` | Removes two unused includes that Windows doesn't have |
| `silopkg.py` | Builds the tool for Windows, [below](#the-windows-build) |
| `LICENSE.mesa` | Mesa's MIT notice |

The two stages compile together, because their varyings and roots must match.

The compiler gets `arch = 7` and the model `pan_get_model()` finds for the raw GPU_ID register, `0x74021000` (Mesa's 7.4.2, "G52 r1"). It's an optimised debug build, so Mesa's assertions and NIR validation are on.

## The Windows build

`silo build glassdeck-shaderc`, run in `native/`, makes a Windows program that only needs DLLs Windows 10 and 11 include. It's the same Mesa, options and tool as the Docker build, plus one patch. `crates/glassdeck-slang` runs it to pack canvases for the keyboard, without Docker. `glassdeck-gpu --driver murrine` uses that code.

It's built with `llvm-mingw`'s Clang, and needs `-mno-ms-bitfields`. Mesa relies on GCC's struct packing, and Clang can't use that when it targets MSVC. Don't turn off the size checks that fail there: the GPU code could be wrong.

**Which compiler builds Mesa changes the GPU code.** On our 3 shaders and the canvases' 18 functions:

| Builds of Mesa | GPU code |
|---|---|
| This one (Clang 23) and one in Docker with Debian 13's Clang | The same for all 21 |
| Either of those and the normal Docker build (GCC) | Differs for 5: `widgets`, and the fragment shaders of plasma-grid, rain-on-glass, sky-now (its clouds) and warp-field |

We haven't traced why. C doesn't say which of a call's arguments is worked out first, so each compiler could have Mesa make instructions in a different order. It isn't the C library's sort: with a stable one, the same files differed. `compiled/` and the other keyboard results here come from the GCC build. **Clang's code passes the same keyboard tests.** With it for our 3 shaders and all 12 canvases, the same 68 checks passed, and the same 2 canvases failed, whose code is the same in both. All 140 comparison lines we checked (the widgets' and canvases') match the GCC run's. That covers the tests' scenes and frames, not every input. The report doesn't say which code ran, but the package held only Clang's.

## The Mesa patches

### Texture reads

Mesa's lowering assumes v7 texture instructions need the same texture and sampler index in every thread. We haven't tested that on the GPU. For `NonUniformResourceIndex()`, Mesa makes a loop that samples one index at a time. Unpatched 26.3.1 then moves the sample back out of the loop, where threads have different indices again:

- `nir_opt_gcm` pins a `nir_tex` with a non-uniform index.
- By then, `pan_nir_lower_tex` has turned it into `texc1_pan` or `texc2_pan`, which GCM doesn't check.

The patch pins those two. In `compiled/textured.asm`, the `TEXC` is in the loop's `clause_12`, before its jump out; unpatched, it came after the loop. Check this again when changing Mesa's version. `--check` only shows that the output changed, not that it's right.

GCM doesn't check implicit-derivative samples once they're lowered either, and Mesa's earlier `nir_opt_sink` can move them into an `if`. We haven't changed or tested that. `SampleLevel` doesn't use derivatives.

### Faster code

Neither of these is meant to change what's calculated:

- **`fuse-bifrost-shifts.patch`:** Bifrost's bitwise instructions also shift their first source, but Mesa only uses that for kraid, its newer compiler. So `v ^= v >> 16`, which `random` does three times, took two instructions each time. Now an `and`, `or` or `xor` includes a constant 32-bit shift that nothing else uses.
- **`schedule-bifrost-long-chains.patch`:** each tuple has two slots, which Mesa filled by a few rules and then by position. Now the longest chain of instructions still to be scheduled counts too. Mesa's checks on what can go together are the same.

**The first version of the scheduling patch hung the GPU.** Mesa only fills in the offset of a block's last instruction, and a block can have instructions after its `JUMP` that don't depend on it. Mesa only kept the `JUMP` last by giving it a better score, and long chains outweighed that. In the `widgets` shader's path loop, it ended up mid-block with an offset of 0, so it jumped to its own clause forever. Now nothing goes before an instruction that must be last. There are also two checks, and each catches that bug without the other:

- The scheduling patch stops Mesa if a branch isn't last in its block.
- `glassdeck-shaderc` refuses code with a jump to its own clause, before it writes any. That includes a real loop that fits in one clause, which none of our shaders or canvases has.

They can't catch every hang. After changing Mesa or a patch, also check that each shader in `compiled/` has as many jumps to earlier clauses as before. Comparing two builds with the same patch won't show a bug they share.

With the fix, `murrine-test --widgets` passed all 47 checks on the keyboard, including the path scene that hung, with no new GPU faults. None of the canvases' functions has a jump back, so none has a loop.

With both patches, the full test passes and fails the same checks as before, and all 120 of its canvas comparison lines are exactly the same. The benchmark's medians, from one run with each compiler, in ms:

| Canvas | Ours before | Ours with both | ARM's, in the second run |
|---|---|---|---|
| aurora | 30.6 | 26.5 | 21.0 |
| rain-on-glass | 27.4 | 24.7 | 23.5 |
| chrome-silk | 30.9 | 30.7 | 24.8 |
| tesseract | 27.1 | 27.4 | 23.2 |
| gradient | 4.1 | 5.4 | 5.1 |

The other 7 changed by 0.8 ms or less, which could be noise. Gradient's main function only went from 62 tuples to 61, and ARM's time also rose, from 4.1 ms, so its change is probably noise too. ARM's is still clearly faster on aurora, chrome-silk and tesseract. Chrome-silk works out 33 sines for each pixel, and ours took 15.4 ms for 32 of them where ARM's took 12.6 ms. That was right after a GPU hang, so it's rough. We haven't looked into why, or found why aurora and tesseract are slower.

#### Pairing more instructions

**`pair-bifrost-instructions.patch`:** a tuple can read three registers. Mesa also counted a value that `+ADD` gets straight from its own `*FMA`, and never let a pair read four even if one could come from the tuple before. So a multiply-add and an add often couldn't share a tuple. This isn't meant to change what's calculated, and none of the canvases or probes takes more tuples with it.

To check it, a script followed every value through the final code, with Bifrost's delay before a register write can be read. All 113 stages of the canvases and probes calculate the same things with and without it, and stay within the register limits. It caught all 2,940 operands we broke on purpose. It also passed all 11 stages of the shaders in `compiled/`, and caught all 1,600 operands we broke in those. Only `widgets` and `textured` changed, with as many jumps and loops as before. It can't check anything Bifrost does differently from those rules, or the waits for memory and textures, which Mesa adds after scheduling.

**Its pictures are exactly the same on the keyboard.** In report 45, all 12 canvases matched the compiler without it in every pixel of every frame, upright and turned, with recorded inputs. That's 1 frame each, or 10 for flow and liquid-metal. Only chrome-silk and liquid-metal were over the limit against the PC, as before. Of the 120 lines comparing ours, ARM's and the PC's pictures, 117 match report 41's. The other 3 are sky-now's, whose inputs were recorded at another time of day. The new widget shader passed all 47 checks in report 46, and the image shader, which is the same as before, passed all 4 in report 47, with no new GPU faults in either.

In report 46, all 12 jobs that print their header finished normally (status `0x1`), but had the fault address `0x2329ec9a4a`. It was 0 in every earlier report that shows it. It was already there after the first job, which runs no shader, and it's 38 bits long when the GPU has 35-bit addresses. Old data in a register would fit, but we don't know where it came from. The keyboard had restarted since the last report that shows it.

Report 44 timed and counted it. These are core cycles for a frame, in millions, with the live widgets' taken out. "Before" has the square root patch below, but for these, it gives the same code as without it. Pairing alone also gives exactly the code that was tested:

| Canvas | Before | With pairing | ARM's |
|---|---|---|---|
| 32 sines | 9.77 | 7.85 | 7.26 |
| chrome-silk | 20.11 | 18.27 | 15.89 |

The widget samples are rough. Chrome-silk's median frame went from 30.9 ms to 29.0 ms, where ARM's took 24.9 ms in both. Tesseract barely changed. Rain-on-glass was about 5% faster with both patches, but pairing alone only takes it from 380 tuples to 377, not 369, so that result doesn't apply to it.

**`iadd-on-bifrost-fma.patch`:** Mesa's scheduler only put an unsigned 32-bit add in the `*` slot, as `IADDC` with no carry, but NIR's adds come out signed. Without saturation, both add the same bits, so now a signed one can go there too. Every 32-bit add had taken a `+` slot, so integer-heavy code, such as hashes and the pilots, ran with `*` slots empty. Over all the canvases, effects, probes and `compiled/`, tuples went from 6,446 to 5,775 and code from 93,712 bytes to 88,000. Pilots gained most (tesseract's from 662 tuples to 402), and `widgets`' fragment shader went from 692 to 629. Two pixel functions got slightly longer: sky-now's first from 163 to 167 and flow's from 136 to 138. Jumps and loops are the same in every shader. The same value-checking script passed all 68 stages and caught all 520 operands we broke, and the GCC build's 11 stages in `compiled/` passed too (160 of 160 caught). On the keyboard, every canvas drew exactly the pixels it drew before, upright and turned, and the full `murrine-test` gave the same 95 verdicts. Fewer tuples didn't mean much less work, as pilots run far less often than pixel functions: instructions run went down by 3.0% for tesseract, 1.8% for warp-field and 1.4% for audio-spectrum, and by less than 1% for the rest. Core cycles, taken against ARM's in the same run, went down about as much.

#### A square root shortcut that gets subnormals wrong

Mesa works out `sqrt(x)` as `1 / (1 / sqrt(x))`, which takes two special instructions. We tried `x * (1 / sqrt(x))`, with `FMA_RSCALE.left` for the multiply. For the 128,585 normal numbers in report 44, the totals were exactly the same as ARM's: 91,743 exact, 36,827 one float out and 15 further, and the same three worst results. Zero, infinity, negative numbers and NaN were right too. **But negative subnormals gave infinity.** All 506 positive ones were more than one float out too. The report doesn't show them, but the same maths would give infinity. `FRSQ` seems to treat a subnormal as 0, and the multiply doesn't. Mesa's way gives 0 for both, and ARM's gives the right answer for positive ones.

So we don't use it. It took the probe of 32 square roots from 5.08 to 3.14 million core cycles, but chrome-silk and rain-on-glass didn't get faster, and warp-field only by about 3%. ARM may scale `x` first, with `FREXPM` and `FREXPE`. We haven't tried that. `murrine-test --exact` checks square roots.

#### Code that's too long runs slower

For straight-line multiply-adds, these are core cycles for each instruction the core issues, from report 44. **ARM's slows down the same way**, as its code is about as long. It doesn't show up as starving or as more memory reads, so the likely cause is the instruction cache, with misses that its L2 cache serves. That isn't proven.

| Fragment code | Ours | ARM's (its size isn't known) |
|---|---|---|
| 1,872 bytes | 1.01 | 1.01 |
| 2,640 | 1.00 | 1.01 |
| 3,408 | 1.09 | 1.11 |
| 4,176 | 1.29 | 1.32 |
| 4,944 | 1.43 | 1.44 |
| 6,480 | 1.57 | 1.58 |
| 9,552 | 1.51 | 1.51 |

**A canvas can keep a loop with `[loop]`, or ask Mesa to unroll one with `[unroll]`.** Other loops still follow Mesa's rules. With `[loop]`, aurora's main code goes from 4,896 bytes to 2,176. It issues 12% more instructions but takes 15% fewer cycles (14.1 million instead of 16.5, where ARM's takes 13.3). Its median frame went from 26.8 ms to 23.7 ms, where ARM's took 21.8 to 21.9 ms. In report 45, no pixel was more than 1 level from the unrolled one's or from ARM's. `content/canvases/aurora` now uses `[loop]`. **Don't keep every loop.** With `[loop]`, lava-lamp loses its pilot and works out 21 sines for each pixel instead of none. Time both.

**A loop with `continue` unrolls like any other.** Slang compiles `continue` to a one-case `switch`, so Mesa carries a "left the loop" flag round the loop. It's always false on the way back, or the loop would have ended, but only `nir_opt_if` proves that, and Bifrost doesn't run it on G52. So Mesa couldn't count the loop's passes and never unrolled it, however small. `fold_back_edge_conditions` puts in the value an `if` on the way back has already decided, and Mesa's own limits still decide what to unroll. Of all the canvases, effects and `compiled/`, only ripple's code changed: from 992 bytes, 65 tuples and a loop to 768 bytes and 54 tuples, which is what Mesa makes of the same loop written with `if (t >= 0.0) { ... }`. With 64 passes instead of 2, it stays a loop. It's byte for byte the code `[unroll]` gave, which on the keyboard took, in ms:

| Ripple, over the whole layer | With the loop | Unrolled | ARM's |
|---|---|---|---|
| 8 presses, full size | 124.4 | 77.5 | 75.1 |
| 1 press, full size | 17.1 | 10.6 | 11.2 to 11.8 |
| 8 presses, half size | 33.3 | 21.2 | 22.0 to 22.2 |

Unrolled, ripple's last frame is within 1 of ARM's at both sizes, with 1 and 8 presses.

These are each pixel's tuples, with pilots, before and after the first two patches:

| Function | Before | After |
|---|---|---|
| sky-now, first pass | 200 | 165 |
| flow, first pass | 155 | 136 |
| lava-lamp | 97 | 87 |
| aurora, first pass | 391 | 351 |
| rain-on-glass | 409 | 380 |
| `widgets` | 732 | 711 |

No canvas function needs more. Those are counts, not times, and from the Clang build of Mesa.

We also tried:

- **64 random orders for each function:** it saved little more, such as 348 tuples instead of 351 for aurora's first pass.
- **`nir_opt_reassociate` before making pilots, as Asahi does:** it took aurora's first pass to 343, but made lava-lamp and chrome-silk slightly worse. It can also change how floats round, so we don't use it.

## What it accepts

| Accepted | Refused |
|---|---|
| One push constant block (the root), and pointers in it or reached through it | Vertex inputs, uniform and storage buffers, storage images, memory writes |
| Vertex shader: `SV_Position` and user varyings | Other built-in outputs, such as point size and layer; reading the draw index |
| Fragment shader: one colour at location 0, discard | Depth, stencil, coverage or a second colour; reading the framebuffer; per-sample shading; reading the primitive ID, point coordinate or layer |
| 2D textures: `Sample`, `SampleBias`, `SampleLevel`, `Load` | Every other texture type or operation, including size queries |
| Combined ones (`Sampler2D`): the binding is the place in the texture table, and all use sampler 0 | Arrays of them, or using them with separate textures or samplers |
| `half` calculations | |
| Uniform table indices, or others marked `NonUniformResourceIndex()` | Other indices that can differ between threads |
| Constant offsets into the root | Indexing the root dynamically. Put the array behind a pointer |

It also refuses a fragment shader that reads a varying the vertex shader doesn't write, stages with different-sized roots, and more than 512 bytes of push uniforms. Any SPIR-V capability that isn't on its list, and any other SPIR-V warning, is an error.

**Keep `half` values out of memory.** Slang doesn't declare the 16-bit storage they need, so reading them through a pointer isn't refused, and we haven't tested it. Store floats, and convert them.

The disassembly is written first, then checked for a jump to its own clause. The other files are only written if there isn't one. Anything these checks miss that Mesa can't compile stops the tool on a Mesa assertion (exit code 134).

## Canvases

```sh
sh native/glassdeck-shaderc/canvases.sh                # content/canvases/ -> target/canvas-murrine, and each function's stack
sh native/glassdeck-shaderc/canvases.sh --test-data    # also packs them for the keyboard and draws them with GL, for murrine-test
```

It needs the image `run.sh` builds. `glassdeck_slang::murrine` writes each function's glue and compiles it to SPIR-V. All 18 functions in the repo's 12 canvases (each pass, and each canvas's last function) compile, with no changes to the canvases.

- **Root:** 40 bytes for every function: a pointer to the inputs, `time`, `delta`, `index`, then the width and height of the image it draws into, the panel's width and height, and `turned`. If that's 1, the glue turns the picture a half turn for an upside-down panel, so it doesn't need a pass of its own. `ddx` and `ddy` then have the opposite sign, unlike with GL, which turns the finished picture. `frame` is a static variable the glue fills in from it.
- **Inputs:** 32-bit words in order with no gaps, as `InputKind::words` counts them. The glue declares them as single words and arrays of words, so Slang's layout can't add gaps. It converts them, so `half` inputs never come from memory.
- **Changing the root or inputs:** the Murrine compilers' fingerprints change, and with them `MURRINE_CODE`, so boards made before then are refused and made again.
- **Targets:** each one's place in the texture table is its place in the shader, even if a function only reads a later one.
- **Input arrays:** Slang copies the whole inputs for each function they're passed to. Mesa keeps a copy that's indexed in a loop on the stack, so every pixel writes it all there before it does anything else, even if it then returns early. `read_copies_in_place` reads the original instead, with the index limited to the array's length:
  - It only does this if each element is written once, all in one block, from the same element of one array in memory, and that block comes before every read.
  - That's safe because shaders can't write memory, and the tool refuses any that do.
  - Mesa's own `nir_opt_find_array_copies` doesn't work through pointers.
  - It doesn't work for `half` input arrays, as they're converted, so **use `float` arrays in `[Inputs]`**.
- **Stack:** with that, none of the 18 functions needs one. Before, tesseract's `draw` needed 192 bytes and audio-spectrum's `spectrum` 96, the sizes of their input arrays. `murrine` gives each thread a power of two, at least what it needs, up to 4096 bytes. With a stack, both matched GL on a PC to within 2 levels on the keyboard, and nothing wrote to the guard pages. Without one, all 12 canvases' comparisons with the PC's and ARM's pictures are exactly the same as before, off-screen on the keyboard. It hasn't run on the live display yet.
- **Speed:** on the live display, the code before that change drew lava-lamp at 30 fps (12 ms a frame), aurora at 26 to 27 fps (33 ms) and **tesseract at 3.4 to 4 fps (about 265 ms)**. With that change, tesseract got 6.5 to 8 fps (about 137 ms).

**On the keyboard**, all 12 run off-screen with Murrine, at 960x540 with the same inputs as GL. The test needs every channel to be within 4 levels of GL's on a PC (an NVIDIA card). **10 pass, all within 2 levels, and 2 fail.** In those 10, ARM's GL driver, given the same inputs on the same GPU, is also within 2 of both. ARM's driver would fail the same 2.

These are pixels more than 4 levels out. An odd one out differs from two pictures that agree; unclear pixels have none.

| Canvas | Ours and PC | ARM's and PC | Ours and ARM's | Only ours | Only ARM's | Only PC's | Unclear |
|---|---|---|---|---|---|---|---|
| chrome-silk | 16 (largest 6) | 39 (largest 7) | 0 (largest 4) | 0 | 0 | 14 | 27 |
| liquid-metal (10 frames) | 18 (largest 19) | 6 (largest 9) | 8 (largest 18) | 5 | 0 | 4 | 14 |

- **chrome-silk** isn't explained. No pixel is different only in ours, and ours is closer to the PC than ARM's is.
- **liquid-metal:** small differences seem to build up through its feedback. In frames 0 and 1, all three match to within 2 levels. From frame 2 they drift apart, including ARM's from the PC's (by up to 16 levels). It isn't a steady rise, and there's no jump in only one of them. In every comparison from frame 2 on, the largest difference is near one of the four stirrers, where the ripples start. That fits rounding differences carried on by the ripples, but doesn't prove it. flow has feedback too, and none of its 10 frames differ by more than 2.

**Pilot shaders:** `--pilot`, which only canvases use, moves what's the same for a whole draw out of the fragment shader, as ARM's compiler does. Otherwise every pixel repeats it: lava-lamp did 14 sines that only depend on the time, and gradient read its 18 input words.

- `nir_opt_preamble` picks what to move. With fewer than 16 instructions, the shader is left as it is.
- **If it would read a texture, there's no pilot**, as a pilot isn't given any. Mesa can move a read there when its position is the same for the whole draw. Its info doesn't count textures from SPIR-V, so `split_pilot` looks for the reads itself. `cargo test -p glassdeck-slang -- --ignored` checks this with the compiler in `target/native`.
- It becomes a compute shader, `.pilot.bin`, with no stack, textures or barriers. Its push uniforms are the root, then a pointer to where its results go. It's the only shader that can write memory.
- Its results go in the draw's push uniforms, after the root and viewport, so the fragment shader reads them as uniforms. All three share 512 bytes.
- `murrine` runs it as one thread, in an atom of its own that the drawing jobs wait for. The JSON's `pilot` describes it, and a program is refused if its layout isn't the one the fragment shader reads.
- Without `--pilot`, the output is exactly the same, so our own shaders don't change.

**Reading inputs:** `--aligned-pointers`, which only canvases use, promises that every pointer in the root is aligned to 64 bytes. `murrine`'s `Frame` has always done that, and `murrine_canvas.rs` checks it. **Don't lower `Frame`'s alignment.** Two things change, after the pilot has been split off:

- **Loads can move later.** Slang copies a canvas's inputs when its function starts, and Mesa's `nir_opt_sink` can move `load_global` but not `load_global_constant`. So the 22 words of tesseract's that don't fit in push uniforms were read before its early return, by every pixel. They're now `load_global`, marked as memory that doesn't change.
- **Loads can be wider.** Each load works out its own 64-bit address, which takes 3 more instructions. Bifrost's loads must be aligned to their width, and Mesa only knew about 4 bytes. Now it can read up to 4 words at once.

Tesseract goes from 108 tuples to 16 before its early return, from 648 to 606 in its whole main function, and from 911 to 662 in its pilot. In report 49, every picture of the 9 canvases whose code changed was exactly the same as before, upright and turned. The rest of tesseract's numbers are for a whole frame, with the live widgets' work taken out of the counts but not the time:

| Tesseract | Before | With it | ARM's |
|---|---|---|---|
| Instructions the core issued (half our tuples) | 11.98 million | 9.47 million | 8.8 to 9.0 million |
| Core cycles | 16.82 million | 14.48 million | 13.5 to 13.8 million |
| Median frame | 28.1 ms | 25.8 ms | 23.3 to 24.0 ms |

Flow's and gradient's core cycles barely changed. Gradient's median frame went from 3.9 ms to 7.5 ms, but ARM's also went from 4.9 to 8.8, so that's noise.

To check it on the PC, a script followed every route through the 14 stages that changed. It split each load into the words it reads, and checked each address's carries and alignment. Each route calculates the same things as before, and only reads words that were read before. It caught 5,567 of 5,600 operands we broke on purpose, and the other 33 only changed half of a pair that isn't used. Without the option, the output is exactly the same.

**Speed against ARM's driver:** `murrine-test --bench` takes turns drawing the same frames with both, off-screen, upright, at each canvas's own size. These are the medians of 9 frames, one run before pilots and one after, with a still image on the live display and Murrine drawing the widgets. The times include the canvas's script. Differences of about 1 ms or less could be noise.

| Canvas | Ours before | Ours with pilots | ARM's, in the run with pilots |
|---|---|---|---|
| audio-spectrum (no pilot) | 5.2 ms | **5.3 ms** | 11.2 ms |
| aurora | 33.7 ms | 30.6 ms | **21.5 ms** |
| chrome-silk | 31.6 ms | 30.9 ms | **25.0 ms** |
| flow | 12.8 ms | 6.6 ms | 6.8 ms |
| gradient | 8.0 ms | 4.1 ms | 4.1 ms |
| lava-lamp | 11.4 ms | 5.6 ms | 6.2 ms |
| liquid-metal | 11.4 ms | 10.5 ms | 10.5 ms |
| plasma-grid | 11.3 ms | 10.3 ms | 10.1 ms |
| rain-on-glass | 28.8 ms | 27.4 ms | **24.1 ms** |
| sky-now | 12.7 ms | 11.0 ms | 11.1 ms |
| warp-field | 10.9 ms | 9.9 ms | 9.5 ms |
| tesseract, unrolled (the one in the repo) | 117.3 ms | 27.1 ms | **23.4 ms** |
| tesseract, the same in a loop | 43.8 ms | **37.4 ms** | 277.2 ms |
| tesseract, the old shader | 130.4 ms | **119.1 ms** | 183.9 ms |

ARM's is still clearly faster on aurora (1.4 times), chrome-silk (1.2), rain-on-glass (1.1) and the unrolled tesseract (1.2). We don't know why yet. Pilots only take 1 to 9% of the work out of those first three's main shaders.

With pilots, off-screen on the keyboard, the pictures pass and fail the same checks as before, and the unrolled tesseract is within 1 level of ARM's. A few pixels changed in chrome-silk, which was already over the limit, and gradient: working something out in the pilot can round differently. It hasn't run on the live display.

**Float hashes don't match across GPUs.** aurora, flow, rain-on-glass, sky-now and warp-field used to share a float hash, and all but flow had up to thousands of pixels more than 4 levels out, in ours, ARM's or both. With `random` and `random3`, which only use whole numbers, none do.

In sky-now, 76 pixels only differed in ours. Mesa had turned a multiply and an add in the hash into one fused step, which rounds once instead of twice. The hash kept only the fraction of a number in the thousands, so that could turn almost 0 into almost 1, as it did at the worst pixel.

## The widget shader

On the keyboard, `widgets` draws all 8 of `glassdeck-gpu`'s widget scenes, with no channel more than 2 levels from the pictures the GL painter drew on a PC. With `MurrinePainter`, it also draws the real widgets and groups in `glassdeck-gpu`'s captures that closely. On the live display, the parts that stay the same in screenshots of ours and the GL painter's, both on the keyboard, are also within 2 levels. How fast it runs on the GPU hasn't been measured.

On the PC, `glassdeck-gpu`'s tests run its maths, `widget_shading.slang`, in desktop GL, and compare it with the GL painter. They don't run `widgets.slang` itself, so they don't check its pointers, texture table, flat varying or anything Mesa does.

**What the painter must give it:**

- `shapes` and every nonzero `data` must be multiples of 16, because of `loadAligned<16>`. A `Shape` is 160 bytes, so the whole array is aligned if its start is.
- A graph's `data` needs as many `float4`s as its point count (`a.z`), and a path's needs two for each of its curves (`a.y`). Those counts are the only bounds checks. Other kinds don't read `data`, so it can be 0.
- Each pixel also reads its shape through `shapes`, so that memory must last until the fragment job finishes.
- `image` must be in the table for anything that samples: bitmaps, layers and gradients. Sampler 0 must be linear and clamp to the edge. No shape samples otherwise, but the table still needs an entry 0.
- `p` is a smooth `RG32F` varying at offset 0, and the shape's index a flat `R32UI` one at offset 8. The index is the same at all three corners, so the provoking vertex doesn't matter.
- Every quad is drawn, whichever way round its triangles are, so don't cull.

**What it costs** (all **[asm]**; `i128` is a `float4`):

| | Vertex | Fragment |
|---|---|---|
| Code | 1,424 bytes | 10,288 bytes |
| Work registers | 32 | 32 |
| Thread-local stack | 0 | 0 |
| Push uniforms, in 64-bit slots | 6 | 3 |

Every fragment also reads the flat index, and its shape's kind. Here's what it loads in all, with `n` curves:

| Kind | Loads for each pixel | If it has more |
|---|---|---|
| Rect | 5 | Gradient: 7 and a sample. Stroke: 1 more |
| Arc, Shadow | 4 | |
| Graph | 11 | Fill: 14 |
| Bitmap, Layer | 5 and a sample | |
| Path | 5 + 2n | Gradient: 7 + 2n and a sample |

- **Curves:** each takes an `i128` and an `i64`. A pass through the loop is 139 instructions in 101 tuples, whether or not the curve crosses a ray, because Mesa turned those branches into selects. Slang's `[branch]` didn't stop it: the code came out the same.
- **Alignment:** without `loadAligned`, the fragment shader was 14,928 bytes, with 116 `LOAD.i32`s and 2 `LOAD.i64`s in all. Now it has 20 `i128`s, 16 `i64`s and 9 `i32`s.
- **Flat varyings:** passing `a`, `b` and both kinds that way left 14 `i128`s, 11 `i64`s and 4 `i32`s, but used 64 work registers and 64 bytes per vertex instead of 12. That halves how many threads fit, so it isn't used.
- **Textures:** there are 4 places that sample, each with its own loop for `NonUniformResourceIndex()`. In all 4, the `TEXC` is in the loop, before the jump out of it. The only other loop is over a path's curves.

**Guards:** every read through `data` comes after its guard **[asm]**. Graphs read it after the check for at least two points, and paths after the loop's test. Only those two kinds load the `data` pointer. Check this again after any change to the shader or Mesa.

## Output

| File | Contents |
|---|---|
| `NAME.vert.bin` | The position shader at 0, then the varying shader at `varying_shader.offset` |
| `NAME.frag.bin` | The fragment shader |
| `NAME.json` | What the driver needs, below |
| `NAME.asm` | Mesa's disassembly, for reading only |

JSON numbers are decimal and sizes are in bytes, except `push_uniforms` (64-bit slots). Every key is always present.

| Key | Meaning |
|---|---|
| `gpu_id` | The raw GPU_ID this was compiled for |
| `root_bytes` | The root's size, rounded up to 8 |
| `viewport_offset` | Where the viewport goes in the push uniforms |
| `varying_stride` | Bytes of general varyings per vertex |
| `vertex`, `fragment` | One object per stage |

In both stages:

| Key | Meaning |
|---|---|
| `code_bytes` | The `.bin` file's size |
| `work_registers` | 32 or fewer means 32 per thread, otherwise 64 |
| `preload` | Registers that hold a value at the start |
| `push_uniforms` | 64-bit slots of push uniforms, for `Preload.Uniform count` |
| `textures`, `samplers` | `count` is how many table entries its constant indices need, plus entry 0 if a dynamic index is used. `dynamic` means it also uses indices only known at run time |
| `tls_bytes` | Thread-local stack the stage needs |
| `contains_barrier` | `Shader contains barrier`. Implicit derivatives set it too |
| `varyings` | Varying descriptors in order. `null` is an unused one. `buffer` is `position` or `general`; a general one also has `location`, `offset`, `type` (`f`, `i` or `u`, then 16 or 32) and `components` |

Vertex only: `varying_shader` is `null`, or has its own `offset`, `work_registers` and `preload`.

Fragment only:

| Key | Meaning |
|---|---|
| `colour_type` | The blend descriptor's register format |
| `can_discard` | Set `Shader modifies coverage` |
| `can_forward_kill` | The shader allows `Allow forward pixel to kill`, but blending may not |
| `early_fragment_tests` | It asks for early tests |
| `flat_shading` | It reads flat varyings, so the provoking vertex matters |
| `wait_6`, `wait_7` | `Shader wait dependency 6` and `7` |
| `messages` | The RSD's two `Message Preload`s: `null`, `ld_var` (`varying`, `type`, `components`) or `var_tex` (`varying`, `texture`, `type`, `skip`, `zero_lod`) |

## The ABI

How sure we are of each part:

- **[asm]**: seen in our disassembly.
- **[Mesa]**: read in Mesa 26.3.1's source: PanVK (its Vulkan driver), the compiler, `pan_shader.h` or `v7.xml`.
- **[ours]**: our choice, made by this tool.
- **[inferred]**: not shown by any of those.

`murrine` follows this to draw `triangle`, `textured` and `widgets` on the keyboard, with every pixel checked. That doesn't test anything those three don't use.

### Push uniforms

Both stages can use one block, through `Push uniforms` in both `Draw`s:

```text
0                  the root, as Slang's scalar layout packs it
viewport_offset    f32 scale[3]   = width/2, height/2, max_z - min_z
        + 12       f32 offset[3]  = x + width/2, y + height/2, min_z
```

- The order is **[ours]**. The reads are **[asm]**: `uN.w0` and `uN.w1` are the words at byte `8N` and `8N + 4`. `triangle` reads the pointer from `u0`, the tint from `u1` and `u2`, and the viewport from `u3` to `u5`.
- The viewport formulas are **[Mesa]**, and the vertex shader applies them. A clip-space y of -1 is the top, as in Vulkan. With no depth buffer, use min z 0 and max z 1 **[inferred]**.
- Only the vertex stage reads the viewport, so `push_uniforms` differs between stages. The compiler adds no push uniforms of its own; the tool checks this **[ours]**.
- PanVK aligns the block to 8 bytes **[Mesa]**. The most Mesa uses is 64 slots (512 bytes), so with the viewport a root can be 488 bytes **[Mesa]**.

### Pointers

Slang's `T*` in the root works all the way to the machine code. The shader builds a 64-bit address with the carry, and uses a plain `LOAD` with no descriptor or bounds check **[asm]**. So a bad pointer, index or offset is a bad GPU access.

- `T*` indices are signed and 32-bit, and are sign-extended **[asm]**.
- Scalar layout puts fields at their natural alignment, so a `float4` only needs 4 bytes. `triangle`'s `Vertex` is 24 bytes: `position` at 0 and `color` at 8 **[asm]**.
- On v7, Mesa splits a load that isn't known to be aligned to its size, rounded up to a power of two **[Mesa]**. These fields are only known to be 4-byte aligned **[inferred]**, so each one is loaded one 32-bit word at a time: 4 loads for `color`, and 2 for `position` **[asm]**. Measure this on the keyboard before choosing data layouts.
- With `loadAligned<16>(&p->field)`, a `float4` is one `LOAD.i128`, and a `float2` one `LOAD.i64` **[asm]**. That address must then be a multiple of 16. `widgets` loads this way.

### Draw

Use an indexed vertex (IDVS) job. Its `Vertex Draw` uses the vertex RSD, and its `Fragment Draw` uses the fragment RSD **[Mesa]**. If `varying_shader` isn't `null`, set `Primitive.Secondary shader` **[Mesa]**.

- **Vertex IDs:** the shader gets the raw ID in `r61` **[asm]**, and the tool treats first vertex, vertex offset and base instance as 0 **[ours]**. So draw from vertex 0 and instance 0, with `Offset start` 0, and put any other start in the root. `SV_VertexID` is then 0, 1, 2 and so on **[inferred]**.
- **One instance:** `Instance size` is 1 **[Mesa]**. Instancing needs padded vertex counts, so don't use it yet.
- **Thread storage:** PanVK always sets `Thread Storage`, even when no stage needs a stack **[Mesa]**. Size it for the larger `tls_bytes`.
- **Clipping:** set `Viewport`'s scissor to the area you draw. PanVK also sets its min and max z **[Mesa]**.

### Attributes, uniform buffers and varyings

There are no attribute or uniform buffer descriptors: both counts are 0 (the tool checks). Varyings need both descriptors and buffers.

Each stage has its own `Attribute` array in `Varyings`, with one entry per `varyings` item. They share one array of `Attribute Buffer`s **[Mesa]**:

| Buffer (PanVK's order) | Stride | Size |
|---|---|---|
| 0: general | `varying_stride` | stride × vertices |
| 1: position | 16 | 16 × vertices |
| then an all-zero entry | | Stops the GPU reading past the end |

- **Memory:** it's written by the GPU, and PanVK aligns it to 64 bytes. Set `Fragment Draw`'s `Position` to buffer 1's address **[Mesa]**. With indices, "vertices" is the highest index + 1 **[inferred]**.
- **Descriptors:** set `Offset enable` to false. A general varying uses buffer 0, its `offset`, and a format matching its `type` and `components` (such as `RGBA32F`). Position uses buffer 1, offset 0 and `SNAP_4` with RGBA order. A `null` item is an unused descriptor, but it still counts **[Mesa]**.
- **Position is descriptor 0:** the position shader depends on this, and writes through the address in `r58`/`r59` with no descriptor **[asm]**. The varying shader uses `LEA_ATTR_IMM` with a descriptor number from 1 up **[asm]**.
- **Fragment descriptors start at 0**, without position, so both stages need their own array **[asm]**.
- Set `Varying count` in each RSD to the length of that stage's `varyings` **[Mesa]**.

### Textures and samplers

In Slang, the table is `[[vk::binding(0, 0)]] Texture2D images[]` and `[[vk::binding(1, 0)]] SamplerState samplers[]` **[ours]**. An array index is the hardware index. Set `Textures` and `Samplers` to contiguous 32-byte descriptors **[Mesa]**.

- A draw can pick any entry: `textured` takes an index from the root with no loop, and from a register for each quad, with a loop **[asm]**. The loop runs once per different texture and sampler pair in an 8-thread warp, so it's slower when neighbouring threads use different ones.
- The RSD's `Texture count` and `Sampler count` are 16 bits **[Mesa]**. Set them to the whole table's length, as PanVK does **[Mesa]**. It must be at least `count`, and longer than every dynamic index.
- What the GPU does with an index past the end, and its largest table size, are unknown. Check indices on the CPU.
- A fragment `messages` entry can also sample a texture (`var_tex`), and uses the same table.
- `Load` uses sampler 0, so it must be valid **[Mesa]**.

### RSD

From `pan_shader_prepare_rsd()` **[Mesa]**:

| Field | Value |
|---|---|
| `Shader` | Code address. PanVK aligns it to 128 bytes |
| `Attribute count`, `Uniform buffer count` | 0 |
| `Varying count` | The length of `varyings` |
| `Shader register allocation` | From `work_registers` |
| `Shader contains barrier` | `contains_barrier` |
| `Preload.Uniform count` | `push_uniforms` |
| Vertex `Preload` | `r58` position address lo, `r59` position address hi, `r61` vertex ID, `r62` instance ID |
| Fragment `Preload` | `r57` primitive ID (refused here), `r58` primitive flags, `r59` fragment position, `r61` sample mask/ID. Always set coverage (`r60`). `r0` to `r7` come from `messages`, not from `Preload` |

**Vertex only**, if `varying_shader` isn't `null`: `Secondary shader` is the code address + its `offset`. `Secondary preload` uses its `preload` and the same uniform count, and `Secondary shader register allocation` uses its `work_registers`.

**Fragment only:**

- `Shader modifies coverage` = `can_discard`, `Shader wait dependency 6` and `7` = `wait_6` and `wait_7`, and both `Message Preload`s come from `messages`.
- `Allow forward pixel to be killed` is true.
- `Allow forward pixel to kill` is `can_forward_kill`, but only for opaque draws that write the whole target. PanVK clears it when blending reads the target.
- With no depth or stencil, `Pixel kill operation` and `ZS update operation` are both `Weak Early`, or `Force Early` if `early_fragment_tests` is set (from `pan_earlyzs.c`). `Depth source` is `Fixed function`, and the depth and alpha test functions are `Always`.
- PanVK also sets `Sample mask` from the pipeline (all ones means no mask) and `Shader depth range fixed` to true.
- The fragment RSD is followed directly by one `Blend` descriptor per render target. Our shaders use the first, as `blend_descriptor_0` **[asm]**. Use fixed-function or opaque blending, with 4 components and `colour_type` as the register format. Blend shaders aren't supported: they'd need a return address, which the JSON doesn't have.

### Texture indices

On the keyboard, 960 neighbouring quads in one draw each picked one of three textures, with an index only known as the shader runs, and every pixel was right. They all used sampler 0, so picking different samplers hasn't been tested. Neither has leaving out the loop or the Mesa patch, so this doesn't show that the GPU needs them.

### Memory

Both are from the keyboard:

- **Coherency:** `murrine` allocates memory with `BASE_MEM_COHERENT_LOCAL`. Without it, the same draw had no faults and wrote the right positions, but the tiler dropped its triangle.
- **Tiler heap:** its end, `top`, must be a valid GPU address too. Our GPU has 35-bit addresses, and a heap ending at 2^35 faulted with `DATA_INVALID_FAULT`.

Code is in memory allocated with `BASE_MEM_PROT_GPU_EX`, which the GPU can't write. We haven't tried it without that flag.
