//! Colors as text.

/// `#rgb`, `#rrggbb` or `#rrggbbaa`, as sRGB from 0 to 1.
pub fn parse_color(text: &str) -> Result<[f32; 4], String> {
    let digits = text.strip_prefix('#').ok_or_else(|| format!("colour {text:?} must start with #"))?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("colour {text:?} has a digit that isn't hex"));
    }
    let expanded: String = match digits.len() {
        3 => digits.chars().flat_map(|c| [c, c]).chain("ff".chars()).collect(),
        6 => format!("{digits}ff"),
        8 => digits.to_owned(),
        _ => return Err(format!("colour {text:?} must be #rgb, #rrggbb or #rrggbbaa")),
    };
    let mut channels = [0.0; 4];
    for (i, channel) in channels.iter_mut().enumerate() {
        let byte = u8::from_str_radix(&expanded[i * 2..i * 2 + 2], 16).expect("checked as hex digits");
        *channel = f32::from(byte) / 255.0;
    }
    Ok(channels)
}
