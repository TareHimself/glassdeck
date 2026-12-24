//! The start of an AFBC picture: a 16-byte header for each 16x16 block, which starts with where its
//! data is.

pub const BLOCK: u32 = 16;
pub const HEADER: usize = 16;

/// How many headers a picture has, with its sides rounded up to whole blocks.
pub fn header_count(width: u32, height: u32) -> usize {
    width.div_ceil(BLOCK) as usize * height.div_ceil(BLOCK) as usize
}

/// The smallest buffer the public kernel takes for an 8-bit 4:2:0 picture: its headers, rounded up to 64
/// bytes, then every block uncompressed.
pub fn driver_minimum(width: u32, height: u32) -> usize {
    let count = header_count(width, height);
    (count * HEADER).next_multiple_of(64) + count * 384
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Headers {
    pub count: usize,
    /// Blocks with no data of their own, such as a block of one colour
    pub without_data: usize,
    /// Where the first and last data starts
    pub data: Option<(u32, u32)>,
}

pub fn read_headers(bytes: &[u8]) -> Headers {
    let mut headers = Headers::default();
    for header in bytes.as_chunks::<HEADER>().0 {
        headers.count += 1;
        match u32::from_le_bytes(header[..4].try_into().expect("four bytes")) {
            0 => headers.without_data += 1,
            at => headers.data = Some(headers.data.map_or((at, at), |(first, last)| (first.min(at), last.max(at)))),
        }
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_blocks_have_headers_too() {
        assert_eq!(header_count(1920, 1088), 8160);
        assert_eq!(header_count(1920, 1080), 8160);
        assert_eq!(header_count(1921, 1), 121);
        assert_eq!(driver_minimum(1920, 1088), 3_264_000);
        assert_eq!(driver_minimum(16, 16), 64 + 384);
    }

    #[test]
    fn headers_say_where_their_data_is() {
        let header = |at: u32| [&at.to_le_bytes()[..], &[0xff; HEADER - 4]].concat();
        let bytes = [header(0x9000), header(0), header(0x8000), header(0xa000), vec![1; HEADER - 1]].concat();
        assert_eq!(read_headers(&bytes), Headers { count: 4, without_data: 1, data: Some((0x8000, 0xa000)) });
        assert_eq!(read_headers(&header(0)), Headers { count: 1, without_data: 1, data: None });
        assert_eq!(read_headers(&[]), Headers::default());
    }
}
