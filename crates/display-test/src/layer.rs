//! What a layer of the display can do, as the driver describes it.

use anyhow::{Context, Result, ensure};

/// `DRM_FORMAT_YUV420_8BIT`: compressed 8-bit 4:2:0
pub const YUV420_8BIT: u32 = u32::from_le_bytes(*b"YU08");

const LINEAR: u64 = 0;
const ARM_AFBC: u64 = 0x08 << 56;
/// The vendor, and Arm's type of layout, which is 0 for AFBC
const ARM_LAYOUT: u64 = 0xfff0 << 48;
const BLOCK_16X16: u64 = 1;
const SPARSE: u64 = 1 << 6;

/// How the decoder's frames might be laid out.
pub const DECODER_AFBC: [u64; 2] = [ARM_AFBC | BLOCK_16X16, ARM_AFBC | BLOCK_16X16 | SPARSE];

pub fn is_afbc(modifier: u64) -> bool {
    modifier & ARM_LAYOUT == ARM_AFBC
}

pub fn format_name(format: u32) -> String {
    let name = format.to_le_bytes();
    if name.iter().all(|byte| byte.is_ascii_graphic() || *byte == b' ') {
        String::from_utf8_lossy(&name).trim_end().to_owned()
    } else {
        format!("{format:#010x}")
    }
}

pub fn modifier_name(modifier: u64) -> String {
    if modifier == LINEAR {
        return "linear".into();
    }
    if !is_afbc(modifier) {
        return format!("{modifier:#018x}");
    }
    let block = match modifier & 0xf {
        1 => "16x16",
        2 => "32x8",
        3 => "64x4",
        4 => "32x8 and 64x4",
        _ => "an unknown block size",
    };
    let flags = ["YTR", "split", "sparse", "CBR", "tiled", "SC", "double body", "BCH", "USM"];
    let set = flags.iter().enumerate().filter(|(bit, _)| modifier & (1 << (bit + 4)) != 0).map(|(_, name)| *name);
    [format!("AFBC {block}")].into_iter().chain(set.map(str::to_owned)).collect::<Vec<_>>().join(", ")
}

/// Each format and modifier in an `IN_FORMATS` blob (the kernel's `drm_format_modifier_blob`).
pub fn read_in_formats(blob: &[u8]) -> Result<Vec<(u32, u64)>> {
    let u32_at = |at: usize| -> Result<u32> {
        let bytes = blob.get(at..at + 4).context("the list of formats is cut off")?;
        Ok(u32::from_le_bytes(bytes.try_into().expect("four bytes")))
    };
    let u64_at = |at: usize| -> Result<u64> { Ok(u64::from(u32_at(at)?) | u64::from(u32_at(at + 4)?) << 32) };
    ensure!(u32_at(0)? == 1, "the list of formats is version {}, not 1", u32_at(0)?);
    let [count_formats, formats_at, count_modifiers, modifiers_at] =
        [8, 12, 16, 20].map(|at| u32_at(at).map(|value| value as usize));
    let (count_formats, formats_at) = (count_formats?, formats_at?);
    let formats = (0..count_formats).map(|i| u32_at(formats_at + i * 4)).collect::<Result<Vec<_>>>()?;

    let mut pairs = Vec::new();
    for i in 0..count_modifiers? {
        let at = modifiers_at.as_ref().map_err(|e| anyhow::anyhow!("{e:#}"))? + i * 24;
        let (mask, first, modifier) = (u64_at(at)?, u32_at(at + 8)? as usize, u64_at(at + 16)?);
        for bit in (0..64).filter(|bit| mask & (1 << bit) != 0) {
            let format = formats.get(first + bit).context("a modifier is for a format that isn't listed")?;
            pairs.push((*format, modifier));
        }
    }
    Ok(pairs)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zpos {
    pub now: u64,
    pub min: u64,
    pub max: u64,
    pub fixed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Layer {
    pub id: u32,
    /// It can be used with the display in use.
    pub on_this_display: bool,
    /// Every choice its `rotation` offers
    pub rotations: Vec<String>,
    pub formats: Vec<(u32, u64)>,
    pub zpos: Option<Zpos>,
}

impl Layer {
    pub fn can_turn(&self) -> bool {
        let offers = |name: &str| self.rotations.iter().any(|rotation| rotation == name);
        offers("rotate-180") || (offers("reflect-x") && offers("reflect-y"))
    }

    pub fn takes(&self, format: u32, modifier: u64) -> bool {
        self.formats.contains(&(format, modifier))
    }

    /// How compressed 8-bit 4:2:0 video can be laid out for this layer.
    pub fn compressed_video(&self) -> impl Iterator<Item = u64> {
        self.formats.iter().filter(|(format, modifier)| *format == YUV420_8BIT && is_afbc(*modifier)).map(|(_, modifier)| *modifier)
    }

    /// Whether it could show compressed video turned, going only by what it says it can do.
    pub fn could_show_turned_video(&self) -> bool {
        self.on_this_display && self.can_turn() && self.compressed_video().next().is_some()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// These layers could show the frames turned. Only showing one would prove it.
    Possible(Vec<u32>),
    /// No layer on this display both turns and lists compressed 8-bit 4:2:0 video.
    NoLayer,
    /// The driver refused each layout we tried, though it might take another.
    Refused,
    /// These layers turn, but they don't list a layout the driver took, or don't say what they take.
    NotTheseLayouts(Vec<u32>),
}

/// What it means that the display driver took compressed 8-bit 4:2:0 frames in the layouts `taken`.
pub fn verdict(layers: &[Layer], taken: &[u64]) -> Verdict {
    let turning = || layers.iter().filter(|layer| layer.on_this_display && layer.can_turn());
    let possible: Vec<u32> =
        turning().filter(|layer| taken.iter().any(|&modifier| layer.takes(YUV420_8BIT, modifier))).map(|layer| layer.id).collect();
    if !possible.is_empty() {
        return Verdict::Possible(possible);
    }
    let might: Vec<u32> =
        turning().filter(|layer| layer.formats.is_empty() || layer.compressed_video().next().is_some()).map(|layer| layer.id).collect();
    match (might.is_empty(), taken.is_empty()) {
        (true, _) => Verdict::NoLayer,
        (false, true) => Verdict::Refused,
        (false, false) => Verdict::NotTheseLayouts(might),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NV12: u32 = u32::from_le_bytes(*b"NV12");

    /// An `IN_FORMATS` blob with `formats`, where each modifier is for the formats in its mask, from `first`.
    fn blob(formats: &[u32], modifiers: &[(u64, u32, u64)]) -> Vec<u8> {
        let modifiers_at = (24 + formats.len() * 4).next_multiple_of(8);
        let header = [1, 0, formats.len() as u32, 24, modifiers.len() as u32, modifiers_at as u32];
        let mut blob: Vec<u8> = header.iter().chain(formats).flat_map(|value| value.to_le_bytes()).collect();
        blob.resize(modifiers_at, 0);
        for &(mask, first, modifier) in modifiers {
            blob.extend(mask.to_le_bytes());
            blob.extend(first.to_le_bytes());
            blob.extend([0; 4]);
            blob.extend(modifier.to_le_bytes());
        }
        blob
    }

    #[test]
    fn formats_are_paired_with_their_modifiers() {
        let [plain, sparse] = DECODER_AFBC;
        let mut formats = vec![0; 70];
        let ten_bit = u32::from_le_bytes(*b"YU10");
        (formats[0], formats[2], formats[66]) = (NV12, YUV420_8BIT, ten_bit);
        let pairs = read_in_formats(&blob(&formats, &[(0b1, 0, LINEAR), (0b100, 0, plain), (0b100, 64, sparse)])).unwrap();
        assert_eq!(pairs, [(NV12, LINEAR), (YUV420_8BIT, plain), (ten_bit, sparse)]);
    }

    #[test]
    fn a_damaged_list_is_refused() {
        let good = blob(&[NV12], &[(1, 0, LINEAR)]);
        assert!(read_in_formats(&good).is_ok());
        for cut in 0..good.len() {
            assert!(read_in_formats(&good[..cut]).is_err(), "cut off at {cut}");
        }
        assert!(read_in_formats(&blob(&[NV12], &[(0b10, 0, LINEAR)])).is_err(), "its second format isn't there");
        assert!(read_in_formats(&[&[2], &good[1..]].concat()).is_err(), "another version");
    }

    #[test]
    fn a_layer_needs_both_flips_and_compressed_video() {
        let layer = |rotations: &[&str], formats: &[(u32, u64)]| Layer {
            rotations: rotations.iter().map(|&name| name.into()).collect(),
            formats: formats.to_vec(),
            on_this_display: true,
            ..Layer::default()
        };
        let compressed = [(YUV420_8BIT, DECODER_AFBC[1])];
        assert!(layer(&["rotate-0", "reflect-x", "reflect-y"], &compressed).could_show_turned_video());
        assert!(layer(&["rotate-180"], &compressed).could_show_turned_video());
        assert!(!layer(&["rotate-0", "reflect-y"], &compressed).could_show_turned_video(), "it can only flip one way");
        assert!(!layer(&["rotate-90", "rotate-270"], &compressed).could_show_turned_video());
        for other in [(NV12, LINEAR), (YUV420_8BIT, LINEAR), (NV12, DECODER_AFBC[0])] {
            assert!(!layer(&["rotate-180"], &[other]).could_show_turned_video(), "{other:?}");
        }
        let elsewhere = Layer { on_this_display: false, ..layer(&["rotate-180"], &compressed) };
        assert!(!elsewhere.could_show_turned_video(), "it's for another display");
    }

    #[test]
    fn its_only_possible_on_a_layer_here_that_turns_and_takes_the_same_layout() {
        let [plain, sparse] = DECODER_AFBC;
        let turning = ["reflect-x", "reflect-y"].map(str::to_owned).to_vec();
        let good = Layer { id: 97, on_this_display: true, rotations: turning, formats: vec![(YUV420_8BIT, sparse)], zpos: None };
        let one_way = Layer { id: 81, rotations: vec!["reflect-y".into()], ..good.clone() };
        let elsewhere = Layer { id: 98, on_this_display: false, ..good.clone() };
        let another_format = Layer { id: 99, formats: vec![(NV12, sparse)], ..good.clone() };
        let layers = [one_way, elsewhere, another_format, good];
        assert_eq!(verdict(&layers, &[plain, sparse]), Verdict::Possible(vec![97]));
        assert_eq!(verdict(&layers[..3], &[plain, sparse]), Verdict::NoLayer);
        assert_eq!(verdict(&layers[..3], &[]), Verdict::NoLayer, "no layer could take them, whatever the driver says");

        assert_eq!(verdict(&layers, &[]), Verdict::Refused, "that isn't a no");
        assert_eq!(verdict(&layers, &[plain]), Verdict::NotTheseLayouts(vec![97]), "it takes another layout");
        let silent = Layer { id: 100, formats: Vec::new(), ..layers[3].clone() };
        assert_eq!(verdict(&[silent], &[sparse]), Verdict::NotTheseLayouts(vec![100]), "it doesn't say what it takes");
    }

    #[test]
    fn layouts_have_readable_names() {
        assert_eq!((format_name(YUV420_8BIT), format_name(1)), ("YU08".into(), "0x00000001".into()));
        assert_eq!(modifier_name(DECODER_AFBC[0]), "AFBC 16x16");
        assert_eq!(modifier_name(DECODER_AFBC[1]), "AFBC 16x16, sparse");
        assert_eq!(modifier_name(ARM_AFBC | 2 | 1 << 4 | 1 << 5), "AFBC 32x8, YTR, split");
        assert_eq!(modifier_name(LINEAR), "linear");
        let afrc = ARM_AFBC | 2 << 52;
        assert!(!is_afbc(afrc) && !is_afbc(LINEAR) && !is_afbc(0x0b << 56 | 1), "other layouts and vendors");
        assert_eq!(modifier_name(afrc), "0x0820000000000000");
    }
}
