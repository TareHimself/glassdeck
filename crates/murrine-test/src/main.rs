//! Runs murrine's checks on the keyboard, off-screen, and prints what happened. With `--arm`,
//! draws the canvases with ARM's driver instead, for the checks to compare with. With `--bench`, times the canvases with both drivers,
//! and with `--counters`, counts what the GPU does for them. Both can take another folder of canvases.
//! With `--exact` and a folder, compares the square roots its canvases draw with the CPU's.
//! With `--canvases`, only checks the canvases, and with `--before`, compares them with older packages'.
//! With `--images`, checks image backgrounds. With `--effects`, times key effects at half and full size. With `--widgets`, only runs the checks up to the widgets, for a shader compiler change.

#[cfg(target_os = "linux")]
mod arm;
#[cfg(target_os = "linux")]
mod astc;
#[cfg(target_os = "linux")]
mod bench;
#[cfg(target_os = "linux")]
mod canvases;
#[cfg(any(target_os = "linux", test))]
mod compare;
#[cfg(target_os = "linux")]
mod counted;
#[cfg(any(target_os = "linux", test))]
mod exact;
#[cfg(target_os = "linux")]
mod effect_counters;
#[cfg(target_os = "linux")]
mod effects;
#[cfg(target_os = "linux")]
mod half_floats;
#[cfg(target_os = "linux")]
mod images;
#[cfg(target_os = "linux")]
mod imported;
#[cfg(target_os = "linux")]
mod painter;
#[cfg(target_os = "linux")]
mod partial;
#[cfg(target_os = "linux")]
mod real_widgets;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod scenes;
#[cfg(target_os = "linux")]
mod live_canvas;
#[cfg(target_os = "linux")]
mod textures;
#[cfg(target_os = "linux")]
mod triangles;
#[cfg(target_os = "linux")]
mod widgets;

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    checks::check_unprivileged()?;
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => checks::run(),
        [mode] if mode == "--arm" => arm::run(),
        [mode] if mode == "--bench" => bench::run(canvases::FOLDER.as_ref()),
        [mode, folder] if mode == "--bench" => bench::run(folder.as_ref()),
        [mode] if mode == "--counters" => counted::run(canvases::FOLDER.as_ref()),
        [mode, folder] if mode == "--counters" => counted::run(folder.as_ref()),
        [mode, folder] if mode == "--exact" => exact::run(folder.as_ref()),
        [mode] if mode == "--canvases" => canvases::run(&checks::heap()?),
        [mode] if mode == "--before" => canvases::run_before(&checks::heap()?),
        [mode] if mode == "--images" => images::run(),
        [mode] if mode == "--effects" => effects::run(effects::FOLDER.as_ref()),
        [mode, folder] if mode == "--effects" => effects::run(folder.as_ref()),
        [mode] if mode == "--effect-counters" => effect_counters::run(effects::FOLDER.as_ref()),
        [mode, folder] if mode == "--effect-counters" => effect_counters::run(folder.as_ref()),
        [mode] if mode == "--astc" => astc::run(&murrine::Kbase::open()?),
        [mode] if mode == "--widgets" => checks::run_widgets().map(drop),
        _ => anyhow::bail!("usage: murrine-test [--arm | --bench [folder] | --counters [folder] | --exact folder | --canvases | --before | --images | --effects [folder] | --effect-counters [folder] | --widgets]"),
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("murrine-test only runs on the keyboard")
}

#[cfg(target_os = "linux")]
mod checks {
    use std::os::fd::OwnedFd;
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, ensure};
    use murrine::abi::{CoreReq, Event, EventCode, VERSION};
    use murrine::framebuffer::{self, Area, Image, MAP_CELL, TILE, TileMap, Tiles};
    use murrine::job::{self, Job};
    use murrine::{Frame, GpuPtr, Kbase, Memory, Work};

    use crate::{canvases, half_floats, imported, partial, real_widgets, textures, triangles, widgets};

    pub const EVENT_WAIT: Duration = Duration::from_secs(10);

    /// What the postinst gives us in /proc/self/status: user nobody, only group video, no
    /// capabilities and no way to regain any.
    const UNPRIVILEGED: [(&str, &str); 5] = [
        ("Uid", "65534 65534 65534 65534"),
        ("Gid", "28 28 28 28"),
        ("Groups", ""),
        ("CapEff", "0000000000000000"),
        ("NoNewPrivs", "1"),
    ];

    pub fn check_unprivileged() -> Result<()> {
        unprivileged().context("not running unprivileged, so not touching the GPU")
    }

    fn unprivileged() -> Result<()> {
        let status = std::fs::read_to_string("/proc/self/status").context("reading our status")?;
        for (field, expected) in UNPRIVILEGED {
            let value = status
                .lines()
                .find_map(|line| line.strip_prefix(field)?.strip_prefix(':'))
                .with_context(|| format!("our status has no {field}"))?;
            let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
            println!("{field}: {value}");
            ensure!(value == expected, "{field} must be '{expected}'");
        }
        Ok(())
    }

    /// Stops at the first GPU error, or at the first group of checks with a wrong picture.
    pub fn run_widgets() -> Result<Kbase> {
        let gpu = Kbase::open().context("step 1, handshake")?;
        print_handshake(&gpu);
        ensure!(gpu.props().cores() == 1, "step 1, handshake: expected 1 core");
        println!("step 1, handshake: PASS");
        first_job(&gpu).context("step 2, first job")?;
        println!("step 2, first job: PASS");
        off_screen_clears(&gpu).context("step 3, off-screen clear")?;
        fenced_clear(&gpu).context("step 4, fence")?;
        triangles::run(&gpu).context("drawing triangles")?;
        textures::run(&gpu).context("drawing textures")?;
        widgets::run(&gpu).context("drawing widgets")?;
        real_widgets::run(&gpu).context("drawing real widgets")?;
        Ok(gpu)
    }

    pub fn run() -> Result<()> {
        let gpu = run_widgets()?;
        partial::run(&gpu).context("replacing parts of an image")?;
        half_floats::run(&gpu).context("using RGBA16F images")?;
        match imported::open_heap()? {
            None => println!("drawing into our own dma-bufs, and canvases: SKIPPED, as we can't use any heap"),
            Some(heap) => {
                imported::run(&gpu, &heap).context("using a dma-buf")?;
                real_widgets::draw_as_the_receiver(&heap).context("drawing as the receiver does")?;
                canvases::run(&heap).context("drawing canvases")?;
            }
        }
        Ok(())
    }

    pub fn heap() -> Result<OwnedFd> {
        imported::open_heap()?.context("we can't use any heap")
    }

    fn print_handshake(gpu: &Kbase) {
        let props = gpu.props();
        let (r, p) = props.gpu_id.revision();
        println!("kbase interface: {}.{}", VERSION.major, VERSION.minor);
        println!("GPU ID: {:#010x} r{r}p{p} (register {:#x})", props.gpu_id.product(), props.gpu_id.0);
        println!("cores: {} (mask {:#x})", props.cores(), props.shader_present);
        println!("address bits: {} virtual, {} physical", props.va_bits, props.pa_bits);
        println!("L2 line: {} bytes", props.l2_line_bytes);
        println!("stacks: {} a core", props.stacks_per_core);
        println!(
            "tiler: {} byte bins, {} active levels (features {:#x})",
            props.tiler_bin_bytes, props.tiler_max_active_levels, props.tiler_features
        );
    }

    fn first_job(gpu: &Kbase) -> Result<()> {
        const JOB: usize = 0;
        const TARGET: usize = 2048;
        const NEIGHBOURS: [usize; 2] = [TARGET - 8, TARGET + 8];
        const BEFORE: u64 = 0x5555_5555_5555_5555;
        const VALUE: u64 = 0x0123_4567_89ab_cdef;
        const ATOM: u8 = 1;

        let mut memory = gpu.alloc(1)?;
        for offset in [NEIGHBOURS[0], TARGET, NEIGHBOURS[1]] {
            memory.write_u64(offset, BEFORE);
        }
        let target = memory.gpu_address(TARGET);
        memory.write_u32s(JOB, &job::write_value(target, VALUE)?);
        println!("job at {:#x}, target at {target:#x}", memory.gpu_address(JOB));

        // SAFETY: the job only writes TARGET and its own header, in `memory`, which stays mapped and
        // untouched until `wait` returns.
        unsafe { gpu.submit(memory.gpu_address(JOB), ATOM, CoreReq::Compute) }?;
        let event = wait(gpu);
        print_job_status(&std::array::from_fn::<_, 16, _>(|i| memory.read_u32(JOB + i * 4)));
        println!("target: {:#018x}, expected {VALUE:#018x}", memory.read_u64(TARGET));

        check_done(&event, ATOM)?;
        ensure!(memory.read_u64(TARGET) == VALUE, "the job didn't write the value");
        for offset in NEIGHBOURS {
            ensure!(memory.read_u64(offset) == BEFORE, "the job also wrote at offset {offset}");
        }
        Ok(())
    }

    pub fn wait(gpu: &Kbase) -> Event {
        let event = or_exit(gpu.next_event(EVENT_WAIT));
        println!("event: {:?}, atom {}", event.code, event.atom_number);
        event
    }

    /// For errors while a job may still be running: exits without unmapping anything, and kbase
    /// stops the job.
    pub fn or_exit<T>(result: Result<T>) -> T {
        result.unwrap_or_else(|e| {
            eprintln!("Error: {e:#}");
            std::process::exit(1)
        })
    }

    /// Takes the events of every atom from `first` to `last`, in any order, then checks them.
    pub fn take_events(gpu: &Kbase, first: u8, last: u8) -> Result<()> {
        let mut events: Vec<Event> =
            (first..=last).map(|_| or_exit(gpu.next_event(EVENT_WAIT))).collect();
        events.sort_by_key(|event| event.atom_number);
        events.iter().zip(first..).try_for_each(|(event, atom)| check_done(event, atom))
    }

    pub fn check_done(event: &Event, atom: u8) -> Result<()> {
        ensure!(event.atom_number == atom, "the event is for atom {}", event.atom_number);
        ensure!(event.code == EventCode::DONE, "the job ended as {:?}", event.code);
        Ok(())
    }

    pub fn print_job_status(job: &[u32]) {
        let [low, high] = job::FAULT_POINTER_WORDS.map(|word| job[word]);
        println!(
            "job header: status {:#x}, fault address {:#x}",
            job[job::EXCEPTION_STATUS_WORD],
            u64::from(high) << 32 | u64::from(low)
        );
    }

    pub const WIDTH: u32 = 200;
    pub const HEIGHT: u32 = 120;
    /// Wider than the image, so writes past a row's end show up.
    pub const STRIDE: u32 = 1024;
    /// Whole tiles, and a tile more, so writes past the last row show up.
    pub const ROWS: u32 = HEIGHT.next_multiple_of(TILE) + TILE;
    pub const UNTOUCHED: u32 = 0x5555_5555;

    /// Each clear's colour has four different bytes, so a swapped channel shows up.
    fn off_screen_clears(gpu: &Kbase) -> Result<()> {
        let bytes = (STRIDE * ROWS) as usize;
        let mut pixels = gpu.alloc(bytes.div_ceil(4096))?;
        for offset in (0..bytes).step_by(4) {
            pixels.write_u32s(offset, &[UNTOUCHED]);
        }
        let image = Image::rgba8(pixels.gpu_address(0), WIDTH, HEIGHT, STRIDE)?;
        let mut frame = Frame::new(gpu, 1)?;
        let mut expected = vec![UNTOUCHED; bytes / 4];

        let all = Area::all(&image);
        let colour = [0x11, 0x22, 0x33, 0x44];
        let pass = Pass { area: all, tiles: all.tiles(), map: None };
        clear(gpu, &mut frame, &image, colour, pass, 1)?;
        check_pixels(&pixels, &mut expected, colour, |_, _| true)
            .context("clearing the whole image")?;
        println!("step 3, clear: PASS");

        let colour = [0x55, 0x66, 0x77, 0x88];
        let pass = Pass { area: all, tiles: Tiles { min: [2, 1], max: [4, 2] }, map: None };
        clear(gpu, &mut frame, &image, colour, pass, 2)?;
        check_pixels(&pixels, &mut expected, colour, |x, y| {
            (1..=2).contains(&(x / 32)) && y / 32 <= 1
        })
        .context("clearing the 32x32 squares that job bounds widen to")?;
        println!("step 3, clear by job bounds: PASS");

        let colour = [0xdd, 0xee, 0xff, 0x21];
        let (min, max) = ([101, 35], [167, 98]);
        let area = Area::new(&image, min, max)?;
        let pass = Pass { area, tiles: area.tiles(), map: None };
        clear(gpu, &mut frame, &image, colour, pass, 3)?;
        check_pixels(&pixels, &mut expected, colour, |x, y| {
            (min[0]..=max[0]).contains(&x) && (min[1]..=max[1]).contains(&y)
        })
        .context("clearing exact pixels")?;
        println!("step 3, clear an exact area: PASS");

        let colour = [0x99, 0xaa, 0xbb, 0xcc];
        let checkered = |x: u32, y: u32| (x + y).is_multiple_of(2);
        let map = TileMap::pack(&image, checkered)?;
        let pass = Pass { area: all, tiles: all.tiles(), map: Some(&map) };
        clear(gpu, &mut frame, &image, colour, pass, 4)?;
        check_pixels(&pixels, &mut expected, colour, |x, y| {
            checkered(x / MAP_CELL, y / MAP_CELL)
        })
        .context("clearing every other cell by tile map")?;
        println!("step 3, clear by tile map: PASS");
        Ok(())
    }

    /// Clears an image the size of the panel, and checks it's all there once the fence signals, before
    /// taking kbase's events: that's all the display has to go on.
    fn fenced_clear(gpu: &Kbase) -> Result<()> {
        const PANEL: [u32; 2] = [1920, 1080];
        const COLOUR: [u8; 4] = [0x12, 0x34, 0x56, 0x78];
        const CLEAR_ATOM: u8 = 5;
        const FENCE_ATOM: u8 = 6;

        let [width, height] = PANEL;
        let count = (width * height) as usize;
        let mut pixels = gpu.alloc((count * 4).div_ceil(4096))?;
        for i in 0..count {
            pixels.write_u32s(i * 4, &[UNTOUCHED]);
        }
        let image = Image::rgba8(pixels.gpu_address(0), width, height, width * 4)?;
        let mut frame = Frame::new(gpu, 1)?;
        let all = Area::all(&image);
        let job = record(&mut frame, &image, COLOUR, Pass { area: all, tiles: all.tiles(), map: None })?;

        let started = Instant::now();
        // SAFETY: as in `clear`, until both events below. Any error before then exits.
        let work = Work {
            chain: job.address(),
            atom_number: CLEAR_ATOM,
            needs: CoreReq::Fragment,
        };
        let fence = or_exit(unsafe { gpu.submit_linked(&[work], FENCE_ATOM) });
        println!("fence right after submitting: {:?}", or_exit(fence.state()));
        or_exit(fence.wait(EVENT_WAIT));
        println!("fence signalled {:?} after submitting", started.elapsed());
        let colour = u32::from_le_bytes(COLOUR);
        let wrong = (0..count).filter(|i| pixels.read_u32(i * 4) != colour).count();

        let mut events = [wait(gpu), wait(gpu)];
        print_job_status(&frame.read(job));
        events.sort_by_key(|event| event.atom_number);
        check_done(&events[0], CLEAR_ATOM)?;
        check_done(&events[1], FENCE_ATOM)?;
        ensure!(wrong == 0, "{wrong} of {count} pixels weren't cleared when the fence signalled");
        println!("step 4, fence: PASS");
        Ok(())
    }

    struct Pass<'a> {
        area: Area,
        tiles: Tiles,
        map: Option<&'a [u32]>,
    }

    fn clear(
        gpu: &Kbase,
        frame: &mut Frame,
        image: &Image,
        colour: [u8; 4],
        pass: Pass,
        atom: u8,
    ) -> Result<()> {
        // SAFETY: each clear waits for its job, so none is running.
        unsafe { frame.reset() };
        let job = record(frame, image, colour, pass)?;
        // SAFETY: the job only reads `frame` and writes its own header and the image, all of which
        // stay mapped and untouched until `wait` returns.
        unsafe { gpu.submit(job.address(), atom, CoreReq::Fragment) }?;
        let event = wait(gpu);
        print_job_status(&frame.read(job));
        check_done(&event, atom)
    }

    fn record(frame: &mut Frame, image: &Image, colour: [u8; 4], pass: Pass) -> Result<GpuPtr<Job>> {
        let samples = frame.push(&framebuffer::sample_locations())?;
        let framebuffer = frame.push(&framebuffer::clear(image, pass.area, colour, samples, None)?)?;
        let map = pass.map.map(|map| frame.push_slice(map)).transpose()?;
        frame.push(&job::fragment(framebuffer, pass.tiles, map)?)
    }

    /// Checks every pixel, and the memory around the image, now that `cleared` pixels are `colour`.
    fn check_pixels(
        pixels: &Memory,
        expected: &mut [u32],
        colour: [u8; 4],
        cleared: impl Fn(u32, u32) -> bool,
    ) -> Result<()> {
        let colour = u32::from_le_bytes(colour);
        let row = STRIDE / 4;
        for y in 0..HEIGHT {
            for x in (0..WIDTH).filter(|&x| cleared(x, y)) {
                expected[(y * row + x) as usize] = colour;
            }
        }
        let wrong: Vec<(u32, u32, u32)> = (0..)
            .zip(expected.iter())
            .map(|(i, &want)| (i, want, pixels.read_u32(i as usize * 4)))
            .filter(|(_, want, got)| want != got)
            .collect();
        let inside = wrong.iter().filter(|(i, ..)| i % row < WIDTH && i / row < HEIGHT).count();
        for (i, want, got) in wrong.iter().take(8) {
            println!("({}, {}): {got:#010x}, expected {want:#010x}", i % row, i / row);
        }
        ensure!(
            wrong.is_empty(),
            "{inside} wrong pixels in the image, and {} outside it",
            wrong.len() - inside
        );
        Ok(())
    }
}
