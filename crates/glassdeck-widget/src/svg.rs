//! SVG images, kept to what's safe to draw from a package someone else made. usvg and resvg would
//! otherwise open the files an SVG names, and can use any amount of memory, which stops every widget.

use anyhow::{Context, Result, anyhow, ensure};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{ClipPath, Group, ImageHrefResolver, Node, Options, Tree, roxmltree};

use crate::path::svg_numbers_fit;

const MAX_BYTES: usize = 256 * 1024;
const MAX_NODES: u32 = 50_000;
const MAX_DEPTH: u32 = 64;
/// The most memory the layers being drawn at once can take.
const MAX_LAYER_BYTES: f64 = 128.0 * 1024.0 * 1024.0;
/// resvg keeps a layer within this many times its canvas each way, and adds an edge around it.
const LAYER_REACH: f32 = 5.0;
const LAYER_EDGE: f32 = 4.0;
/// These load pictures, or repeat or filter drawing at any size.
const REFUSED: [&str; 7] = ["image", "feImage", "use", "marker", "pattern", "filter", "mask"];
/// What decides how many curves a shape is made of.
const GEOMETRY: [&str; 16] = ["d", "points", "x", "y", "x1", "y1", "x2", "y2", "cx", "cy", "r", "rx", "ry", "width", "height", "viewBox"];

pub struct Svg {
    tree: Tree,
    layers: Layers,
}

impl Svg {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= MAX_BYTES, "an SVG can be up to {MAX_BYTES} bytes, not {}", bytes.len());
        let text = std::str::from_utf8(bytes).context("an SVG must be UTF-8 text")?;
        let xml = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: MAX_NODES, ..Default::default() };
        let document = roxmltree::Document::parse_with_options(text, xml)?;
        for element in document.descendants().filter(roxmltree::Node::is_element) {
            let name = element.tag_name().name();
            ensure!(!REFUSED.contains(&name), "an SVG can't have <{name}>");
            for attribute in element.attributes().filter(|a| GEOMETRY.contains(&a.name())) {
                ensure!(svg_numbers_fit(attribute.value()), "<{name}>'s {} has a number that's too big", attribute.name());
            }
        }
        let no_pictures = ImageHrefResolver { resolve_data: Box::new(|_, _, _| None), resolve_string: Box::new(|_, _| None) };
        let options = Options { image_href_resolver: no_pictures, max_depth: MAX_DEPTH, ..Options::default() };
        let tree = Tree::from_xmltree(&document, &options)?;
        let layers = Layers::of(tree.root());
        Ok(Self { tree, layers })
    }

    /// Its own width and height.
    pub fn size(&self) -> (f32, f32) {
        (self.tree.size().width(), self.tree.size().height())
    }

    pub fn draw(&self, transform: Transform, pixmap: &mut Pixmap) -> Result<()> {
        let (sx, sy) = transform.get_scale();
        let side = |size: f32, scale: f32, canvas: u32| f64::from((size * scale + LAYER_EDGE).min(canvas as f32 * LAYER_REACH));
        let layer = side(self.layers.width, sx, pixmap.width()) * side(self.layers.height, sy, pixmap.height()) * 4.0;
        if layer * self.layers.deep as f64 > MAX_LAYER_BYTES {
            return Err(anyhow!("its {} layers are too big to draw", self.layers.deep));
        }
        resvg::render(&self.tree, transform, &mut pixmap.as_mut());
        Ok(())
    }
}

/// The pictures resvg has in memory at once for groups that are drawn apart, such as see-through or
/// clipped ones: how many, and the biggest's width and height in the SVG's own units.
#[derive(Clone, Copy, Default)]
struct Layers {
    deep: usize,
    width: f32,
    height: f32,
}

impl Layers {
    fn of(group: &Group) -> Self {
        let mut inside = Self::default();
        for child in group.children() {
            if let Node::Group(child) = child {
                inside = inside.or(Self::of(child));
            }
        }
        // resvg makes no layer for a group with no size
        let Some(bounds) = group.abs_layer_bounding_box().filter(|_| group.should_isolate()) else { return inside };
        let clip = group.clip_path().map(Self::of_clip).unwrap_or_default();
        let own = Self { deep: 0, width: bounds.width(), height: bounds.height() };
        let most = inside.or(clip).or(own);
        Self { deep: most.deep + 1, ..most }
    }

    /// Each clip path in a chain of them gets its own picture.
    fn of_clip(clip: &ClipPath) -> Self {
        let chained = clip.clip_path().map(Self::of_clip).unwrap_or_default();
        let most = Self::of(clip.root()).or(chained);
        Self { deep: most.deep + 1, ..most }
    }

    /// The most either could need.
    fn or(self, other: Self) -> Self {
        Self { deep: self.deep.max(other.deep), width: self.width.max(other.width), height: self.height.max(other.height) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(inside: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="16" height="16">{inside}</svg>"#)
    }

    fn refused(text: &str) -> String {
        format!("{:#}", Svg::read(text.as_bytes()).err().expect(text))
    }

    #[test]
    fn it_draws_shapes_groups_gradients_and_clips() {
        let icon = svg(r##"<defs><linearGradient id="g"><stop stop-color="#1e2030"/></linearGradient><clipPath id="c"><rect width="8" height="16"/></clipPath></defs>
            <style>.a { fill: #1e9999 }</style>
            <g opacity="0.5" clip-path="url(#c)"><rect width="16" height="16" fill="url(#g)"/><circle class="a" cx="4" cy="4" r="2"/></g>"##);
        let icon = Svg::read(format!("<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">{icon}").as_bytes()).unwrap();
        let mut pixmap = Pixmap::new(16, 16).unwrap();
        icon.draw(Transform::identity(), &mut pixmap).unwrap();
        assert!(pixmap.pixel(2, 8).unwrap().alpha() > 0 && pixmap.pixel(12, 8).unwrap().alpha() == 0);
    }

    #[test]
    fn it_never_opens_a_file_or_a_picture() {
        let picture = std::env::temp_dir().join(format!("glassdeck-svg-{}.png", std::process::id()));
        let mut green = Pixmap::new(4, 4).unwrap();
        green.fill(resvg::tiny_skia::Color::from_rgba8(0, 255, 0, 255));
        std::fs::write(&picture, green.encode_png().unwrap()).unwrap();
        let named = svg(&format!(r#"<image xlink:href="{}" width="16" height="16"/>"#, picture.display()));
        let error = refused(&named);
        std::fs::remove_file(&picture).unwrap();
        assert!(error.contains("can't have <image>"), "{error}");
        assert!(refused(&svg(r#"<image href="data:image/png;base64,AAAA" width="1" height="1"/>"#)).contains("<image>"));
    }

    #[test]
    fn it_refuses_what_could_use_any_amount_of_memory() {
        for name in REFUSED {
            assert!(refused(&svg(&format!("<g><{name}/></g>"))).contains(&format!("<{name}>")));
        }
        for shape in [r#"<path d="M0 0A1e300 1e300 0 0 1 5 5"/>"#, r#"<rect width="1e30" height="9" rx="4"/>"#, r#"<ellipse rx="5" ry="1e30"/>"#] {
            assert!(refused(&svg(shape)).contains("too big"), "{shape}");
        }
        let entity = r#"<!DOCTYPE svg [<!ENTITY far "1e300">]>"#;
        assert!(refused(&format!("{entity}{}", svg(r#"<path d="M0 0A&far; 1 0 0 1 5 5"/>"#))).contains("too big"));
        refused(&svg(&format!("{}{}", "<g>".repeat(200), "</g>".repeat(200))));
        refused(&svg(&"<g/>".repeat(60_000)));
        assert!(refused(&" ".repeat(MAX_BYTES + 1)).contains("up to"));
        let compressed = [0x1f, 0x8b, 8, 0];
        assert!(Svg::read(&compressed).is_err());
    }

    #[test]
    fn its_layers_have_to_fit_in_memory() {
        let nested = |deep: usize| svg(&format!("{}<rect width=\"16\" height=\"16\"/>{}", r#"<g opacity="0.5">"#.repeat(deep), "</g>".repeat(deep)));
        let drawn = |text: &str, side: u32| {
            let icon = Svg::read(text.as_bytes()).unwrap();
            let scale = side as f32 / 16.0;
            icon.draw(Transform::from_scale(scale, scale), &mut Pixmap::new(side, side).unwrap())
        };
        drawn(&nested(30), 64).unwrap();
        drawn(&nested(4), 1080).unwrap();
        assert!(format!("{:#}", drawn(&nested(40), 1080).unwrap_err()).contains("40 layers"));
        let clips: String = (0..40).map(|n| format!(r##"<clipPath id="c{n}" clip-path="url(#c{})"><rect width="16" height="16"/></clipPath>"##, n + 1)).collect();
        assert!(drawn(&svg(&format!(r##"<defs>{clips}</defs><rect width="16" height="16" clip-path="url(#c0)"/>"##)), 1080).is_err());
    }
}
