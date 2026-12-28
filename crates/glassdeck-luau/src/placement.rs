//! Where widgets sit on the panel, and the rules a layout must keep. An instance's number is its
//! place in the list, on both host and keyboard.

use anyhow::{Result, bail, ensure};
use glassdeck_layout::{PANEL_HEIGHT, PANEL_WIDTH};
use glassdeck_package::{QualifiedId, Size, WidgetSize};

/// The whole panel in pixels: widgets go anywhere on it, and the widget area is only a guide they snap to.
pub const PANEL: Size = Size { w: PANEL_WIDTH as u32, h: PANEL_HEIGHT as u32 };

/// Where an instance sits on the panel, from its top left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Placement {
    pub fn overlaps(&self, other: &Placement) -> bool {
        self.x < other.x + other.w && other.x < self.x + self.w && self.y < other.y + other.h && other.y < self.y + self.h
    }
}

/// One widget in a layout: which package, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedWidget {
    pub package: QualifiedId,
    pub placement: Placement,
}

/// A layout stays on the panel, keeps each widget's allowed sizes and never overlaps.
/// `size_of` gives an installed widget's sizes, and `None` for anything that isn't one.
pub fn check_widgets(widgets: &[PlacedWidget], size_of: impl Fn(&QualifiedId) -> Option<WidgetSize>) -> Result<()> {
    ensure!(widgets.len() <= usize::from(u16::MAX), "a layout holds at most {} widgets", u16::MAX);
    for (index, widget) in widgets.iter().enumerate() {
        let Placement { x, y, w, h } = widget.placement;
        let name = format!("widget {index} ({})", widget.package);
        let Some(sizes) = size_of(&widget.package) else { bail!("{name}: no widget with that id is installed") };
        ensure!(sizes.resize.allows(sizes.size, Size { w, h }), "{name}: {w}x{h} is not a size this widget allows");
        ensure!(x + w <= PANEL.w && y + h <= PANEL.h, "{name}: reaches off the {}x{} panel", PANEL.w, PANEL.h);
        if let Some(other) = widgets[..index].iter().position(|o| o.placement.overlaps(&widget.placement)) {
            bail!("{name}: overlaps widget {other} ({})", widgets[other].package);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_package::Resize;

    fn clock(id: &QualifiedId) -> Option<WidgetSize> {
        (id.as_str() == "widget.local.user.clock").then_some(WidgetSize {
            size: Size { w: 240, h: 120 },
            resize: Resize::Between { min: Size { w: 160, h: 80 }, max: Size { w: 480, h: 240 } },
        })
    }

    fn widget(x: u32, y: u32, w: u32, h: u32) -> PlacedWidget {
        PlacedWidget { package: QualifiedId::parse("widget.local.user.clock").unwrap(), placement: Placement { x, y, w, h } }
    }

    #[test]
    fn accepts_widgets_side_by_side() {
        check_widgets(&[widget(8, 0, 240, 120), widget(248, 0, 240, 120)], clock).unwrap();
    }

    #[test]
    fn accepts_any_whole_pixel_position_on_the_panel_keys_included() {
        check_widgets(&[widget(4, 3, 240, 120), widget(1680, 960, 240, 120)], clock).unwrap();
    }

    #[test]
    fn refuses_bad_placements_with_a_reason() {
        let nope = PlacedWidget { package: QualifiedId::parse("widget.local.user.nope").unwrap(), placement: Placement { x: 0, y: 0, w: 8, h: 8 } };
        let cases = [
            (vec![widget(0, 0, 100, 120)], "not a size"),
            (vec![widget(1800, 0, 240, 120)], "off the 1920x1080 panel"),
            (vec![widget(0, 1000, 240, 120)], "off the 1920x1080 panel"),
            (vec![widget(0, 0, 240, 120), widget(232, 0, 240, 120)], "overlaps widget 0"),
            (vec![nope], "no widget"),
        ];
        for (widgets, reason) in cases {
            let error = format!("{:#}", check_widgets(&widgets, clock).unwrap_err());
            assert!(error.contains(reason), "{error}");
        }
    }
}
