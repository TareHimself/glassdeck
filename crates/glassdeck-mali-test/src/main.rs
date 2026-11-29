//! Runs glassdeck-mali's checks on the keyboard, off-screen, and prints what happened.

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    checks::run()
}

#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("glassdeck-mali-test only runs on the keyboard")
}

#[cfg(target_os = "linux")]
mod checks {
    use std::time::Duration;

    use anyhow::{Context, Result, ensure};
    use glassdeck_mali::abi::{EventCode, VERSION};
    use glassdeck_mali::{Kbase, Memory, job};

    const EVENT_WAIT: Duration = Duration::from_secs(10);

    /// What the postinst gives us in /proc/self/status: user nobody, only group video, no
    /// capabilities and no way to regain any.
    const UNPRIVILEGED: [(&str, &str); 5] = [
        ("Uid", "65534 65534 65534 65534"),
        ("Gid", "28 28 28 28"),
        ("Groups", ""),
        ("CapEff", "0000000000000000"),
        ("NoNewPrivs", "1"),
    ];

    fn check_unprivileged() -> Result<()> {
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

    pub fn run() -> Result<()> {
        check_unprivileged().context("not running unprivileged, so not touching the GPU")?;
        let gpu = Kbase::open().context("step 1, handshake")?;
        print_handshake(&gpu);
        ensure!(gpu.props().cores() == 1, "step 1, handshake: expected 1 core");
        println!("step 1, handshake: PASS");
        first_job(&gpu).context("step 2, first job")?;
        println!("step 2, first job: PASS");
        Ok(())
    }

    fn print_handshake(gpu: &Kbase) {
        let props = gpu.props();
        let (r, p) = props.gpu_id.revision();
        println!("kbase interface: {}.{}", VERSION.major, VERSION.minor);
        println!("GPU ID: {:#010x} r{r}p{p} (register {:#x})", props.gpu_id.product(), props.gpu_id.0);
        println!("cores: {} (mask {:#x})", props.cores(), props.shader_present);
        println!("address bits: {} virtual, {} physical", props.va_bits, props.pa_bits);
        println!("L2 line: {} bytes", props.l2_line_bytes);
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
        memory.write_u32s(JOB, &job::write_value(target, VALUE));
        println!("job at {:#x}, target at {target:#x}", memory.gpu_address(JOB));

        // SAFETY: the job only writes TARGET and its own header, in `memory`, which stays mapped and
        // untouched until the event. Without one it's never unmapped: kbase stops the job at exit.
        unsafe { gpu.submit(memory.gpu_address(JOB), ATOM) }?;
        let event = match gpu.next_event(EVENT_WAIT) {
            Ok(event) => event,
            Err(e) => {
                std::mem::forget(memory);
                return Err(e);
            }
        };
        println!("event: {:?}, atom {}", event.code, event.atom_number);
        print_job_status(&memory, JOB);
        println!("target: {:#018x}, expected {VALUE:#018x}", memory.read_u64(TARGET));

        ensure!(event.atom_number == ATOM, "the event is for atom {}", event.atom_number);
        ensure!(event.code == EventCode::DONE, "the job ended as {:?}", event.code);
        ensure!(memory.read_u64(TARGET) == VALUE, "the job didn't write the value");
        for offset in NEIGHBOURS {
            ensure!(memory.read_u64(offset) == BEFORE, "the job also wrote at offset {offset}");
        }
        Ok(())
    }

    fn print_job_status(memory: &Memory, job: usize) {
        let word = |index: usize| memory.read_u32(job + index * 4);
        let [low, high] = job::FAULT_POINTER_WORDS.map(word);
        println!(
            "job header: status {:#x}, fault address {:#x}",
            word(job::EXCEPTION_STATUS_WORD),
            u64::from(high) << 32 | u64::from(low)
        );
    }
}
