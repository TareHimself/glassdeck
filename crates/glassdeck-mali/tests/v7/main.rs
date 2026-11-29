//! Checks the descriptors against bytes from Mesa's own packing code. genxml/golden.py writes
//! golden.txt, and says how to run a bigger check.

mod readers;

use std::collections::{HashMap, HashSet};
use std::{env, fs};

use glassdeck_mali::job;
use glassdeck_mali::v7::*;

pub struct Raw<'a> {
    values: &'a [u64],
}

impl Raw<'_> {
    pub fn u64(&mut self) -> u64 {
        let (&value, rest) = self.values.split_first().expect("too few values");
        self.values = rest;
        value
    }

    pub fn u32(&mut self) -> u32 {
        self.u64().try_into().unwrap()
    }

    pub fn i32(&mut self) -> i32 {
        self.u64().cast_signed().try_into().unwrap()
    }

    pub fn f32(&mut self) -> f32 {
        f32::from_bits(self.u32())
    }

    pub fn bool(&mut self) -> bool {
        self.choose(&[false, true], u32::from)
    }

    pub fn take_zero(&mut self) -> bool {
        let zero = self.values[0] == 0;
        if zero {
            self.values = &self.values[1..];
        }
        zero
    }

    pub fn choose<T: Copy>(&mut self, values: &[T], number: fn(T) -> u32) -> T {
        let wanted = self.u32();
        *values.iter().find(|value| number(**value) == wanted).expect("no such value")
    }

    pub fn pixel_format(&mut self) -> PixelFormat {
        let bits = self.u64();
        PixelFormat {
            format: readers::read_format(&mut Raw { values: &[bits >> 12 & 0xff] }),
            order: readers::read_rgb_component_order(&mut Raw { values: &[bits & 0xfff] }),
            srgb: bits >> 20 == 1,
        }
    }

    pub fn swizzle(&mut self) -> [Channel; 4] {
        let bits = self.u64();
        [0, 3, 6, 9]
            .map(|shift| readers::read_channel(&mut Raw { values: &[bits >> shift & 0b111] }))
    }
}

struct Golden<'a> {
    facts: HashMap<&'a str, usize>,
    cases: Vec<(&'a str, Vec<u64>, &'a str)>,
}

impl<'a> Golden<'a> {
    fn parse(text: &'a str) -> Self {
        let mut golden = Self { facts: HashMap::new(), cases: Vec::new() };
        for line in text.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["fact", name, value] => {
                    assert_eq!(golden.facts.insert(name, value.parse().unwrap()), None, "{name}");
                }
                [name, values, result] => {
                    let values = values.split_whitespace();
                    let values = values.map(|v| u64::from_str_radix(v, 16).unwrap()).collect();
                    golden.cases.push((name, values, result));
                }
                _ => panic!("bad line: {line}"),
            }
        }
        golden
    }
}

fn check_cases(cases: &[(&str, Vec<u64>, &str)]) {
    let mut failures = Vec::new();
    for (name, values, theirs) in cases {
        let mut raw = Raw { values };
        let packed = readers::pack(name, &mut raw);
        assert!(raw.values.is_empty(), "{name} left {} values", raw.values.len());
        let matches = match (&packed, *theirs) {
            (Err(_), "assert" | "lossy") => true,
            (Ok(words), theirs) => {
                let ours = words.iter().map(|word| format!("{word:x}")).collect::<Vec<_>>();
                ours.join(" ") == theirs
            }
            (Err(_), _) => false,
        };
        if !matches {
            failures.push(format!("{name} {values:x?}\n  ours: {packed:x?}\n  Mesa: {theirs}"));
        }
    }
    let shown = failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n");
    assert!(failures.is_empty(), "{} of {} differ:\n{shown}", failures.len(), cases.len());
}

#[test]
fn everything_packs_as_mesa_packs_it() {
    let golden = Golden::parse(include_str!("golden.txt"));
    check_cases(&golden.cases);

    let tested = golden.cases.iter().map(|(name, _, _)| *name).collect::<HashSet<_>>();
    assert_eq!(tested, readers::CASES.iter().copied().collect());
}

#[test]
fn sizes_alignments_offsets_and_values_match_mesa() {
    let golden = Golden::parse(include_str!("golden.txt"));
    let ours = readers::FACTS.iter().copied().collect::<HashMap<_, _>>();
    assert_eq!(ours.len(), readers::FACTS.len());
    assert_eq!(ours, golden.facts);
}

#[test]
fn a_bigger_set_also_matches_mesa() {
    let Some(path) = env::var_os("GLASSDECK_MALI_GOLDEN") else {
        return;
    };
    let text = fs::read_to_string(path).unwrap();
    let golden = Golden::parse(&text);
    assert!(!golden.cases.is_empty());
    check_cases(&golden.cases);
    println!("{} cases match", golden.cases.len());
}

#[test]
fn the_write_value_job_matches_the_one_that_ran_on_the_keyboard() {
    let (target, value) = (0x0000_007f_1234_5800, 0x0123_4567_89ab_cdef);
    let words = WriteValueJob {
        header: JobHeader { r#type: JobType::WriteValue, index: 1, ..JobHeader::default() },
        payload: WriteValueJobPayload {
            address: target,
            immediate_value: value,
            ..WriteValueJobPayload::new(WriteValueType::Immediate64)
        },
    }
    .pack()
    .unwrap();

    let ran = job::write_value(target, value);
    let (job, padding) = ran.split_at(words.len());
    assert_eq!(words, job);
    assert_eq!(padding, [0, 0]);
}

#[test]
fn a_fragment_job_with_one_rgb_target_packs() {
    let (width, height, stride) = (64, 32, 256);
    let framebuffer = Framebuffer {
        parameters: FramebufferParameters {
            width,
            height,
            bound_max_x: width - 1,
            bound_max_y: height - 1,
            tie_break_rule: TieBreakRule::Minus180In0Out,
            effective_tile_size: 256,
            render_target_count: 1,
            color_buffer_allocation: 1024,
            z_internal_format: ZInternalFormat::D24,
            ..FramebufferParameters::default()
        },
    };
    let target = RenderTarget::Rgb(RgbRenderTarget {
        internal_format: ColorBufferInternalFormat::R8G8B8A8,
        write_enable: true,
        writeback_format: ColorFormat::R8G8B8A8,
        writeback_block_format: BlockFormat::Linear,
        writeback_buffer: RtBuffer { base: 0x1_0000_2000, row_stride: stride, surface_stride: 0 },
        clear: RtClear { color_0: 1, color_1: 2, color_2: 3, color_3: 4 },
        ..RgbRenderTarget::new([Channel::R, Channel::G, Channel::B, Channel::A])
    });
    let pointer = FramebufferPointer {
        render_target_count: 1,
        pointer: 0x1_0000_1000,
        ..FramebufferPointer::default()
    };
    let [low, high] = pointer.pack().unwrap();
    let job = FragmentJob {
        header: JobHeader { r#type: JobType::Fragment, index: 1, ..JobHeader::default() },
        payload: FragmentJobPayload {
            bound_max_x: (width - 1) / 16,
            bound_max_y: (height - 1) / 16,
            framebuffer: u64::from(high) << 32 | u64::from(low),
            ..FragmentJobPayload::default()
        },
    };

    let framebuffer = framebuffer.pack().unwrap();
    assert_eq!(framebuffer[8..11], [0x001f_003f, 0, 0x001f_003f]);
    assert_eq!(framebuffer[11], 2 << 6 | 8 << 9 | 1 << 24);
    let target = target.pack().unwrap();
    assert_eq!(target[..2], [1 << 26, 1 | 19 << 3 | 2 << 8 | 0o3210 << 16]);
    assert_eq!(target[8..], [0x2000, 1, 256, 0, 1, 2, 3, 4]);
    let job = job.pack().unwrap();
    assert_eq!(job[4], 1 | 9 << 1 | 1 << 16);
    assert_eq!(job[8..12], [0, 3 | 1 << 16, 0x1001, 1]);
}

#[test]
fn a_pixel_format_is_laid_out_like_mesas_mali_pack_fmt() {
    let memory_format =
        PixelFormat { format: Format::Rgba8Unorm, order: RgbComponentOrder::Bgra, srgb: true };
    assert_eq!(InternalConversion::new(memory_format).pack(), Ok([4 | 187 << 12 | 1 << 20]));
}

#[test]
fn values_that_dont_fit_say_which_field() {
    let payload = FragmentJobPayload { bound_min_x: 1 << 12, ..FragmentJobPayload::default() };
    let error = payload.pack().unwrap_err();
    assert_eq!(error.problem, Problem::TooBig);
    assert_eq!(error.to_string(), "Fragment Job Payload: Bound Min X is too big for its field");

    let problems = [
        (FramebufferPointer::default().pack().unwrap_err(), Problem::TooSmall),
        (
            TilerHeap { size: 4097, ..TilerHeap::default() }.pack().unwrap_err(),
            Problem::NotAMultiple,
        ),
        (
            LocalStorage { wls_instances: 0, ..LocalStorage::default() }.pack().unwrap_err(),
            Problem::NotAPowerOfTwo,
        ),
        (
            Draw { instance_size: 17, ..Draw::default() }.pack().unwrap_err(),
            Problem::NotAPaddedCount,
        ),
        (
            Sampler { lod_bias: 0.1, ..Sampler::default() }.pack().unwrap_err(),
            Problem::NotAMultipleOf1In256,
        ),
    ];
    for (error, problem) in problems {
        assert_eq!(error.problem, problem, "{error}");
    }
}
