//! A slide's free layout: where its parts are drawn on the stage, and the
//! pictures and text boxes added to it, as a presentation program places
//! the objects of a slide. A slide without one is laid out by its type
//! (the projector's own layout); with one, each part it lists is drawn in
//! its frame and the objects are drawn back to front in the list's order.

use crate::model::SlideType;
use crate::style::TextStyle;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

/// The stage every slide is drawn on, in stage pixels; the projector and
/// the editor scale it to fit.
pub const STAGE_WIDTH: u16 = 1920;
pub const STAGE_HEIGHT: u16 = 1080;
/// The smallest width and height of a frame, and how much of it stays on
/// the stage, in stage pixels: a frame can be grabbed again.
pub const MIN_FRAME_SIDE: u16 = 24;
/// Most objects (parts and added pictures and text boxes) one slide's
/// layout lists.
pub const MAX_LAYOUT_ITEMS: usize = 40;

/// A box on the stage, in stage pixels from its top left corner. It may
/// reach past the stage's edges, though `MIN_FRAME_SIDE` of it always stays
/// on it. Reading one rounds and brings each value into that range, so a
/// frame is always one the editor can draw and grab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS, JsonSchema)]
#[ts(export)]
pub struct Frame {
    /// Left edge, from the stage's left.
    #[schemars(range(min = -1896, max = 1896))]
    pub x: i16,
    /// Top edge, from the stage's top.
    #[schemars(range(min = -1056, max = 1056))]
    pub y: i16,
    /// Width.
    #[schemars(range(min = 24, max = 1920))]
    pub w: u16,
    /// Height.
    #[schemars(range(min = 24, max = 1080))]
    pub h: u16,
}

impl Frame {
    /// The frame with each value brought into its range (`Frame`).
    pub fn clamped(x: f64, y: f64, w: f64, h: f64) -> Frame {
        let side = f64::from(MIN_FRAME_SIDE);
        let (stage_w, stage_h) = (f64::from(STAGE_WIDTH), f64::from(STAGE_HEIGHT));
        let finite = |value: f64, fallback: f64| if value.is_finite() { value.round() } else { fallback };
        let w = finite(w, stage_w).clamp(side, stage_w);
        let h = finite(h, stage_h).clamp(side, stage_h);
        let x = finite(x, 0.0).clamp(side - w, stage_w - side);
        let y = finite(y, 0.0).clamp(side - h, stage_h - side);
        // In range by the clamps above, so the casts keep the values.
        Frame { x: x as i16, y: y as i16, w: w as u16, h: h as u16 }
    }
}

impl<'de> Deserialize<'de> for Frame {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// The values as written: any number, brought into range after.
        #[derive(Deserialize)]
        struct Written {
            x: f64,
            y: f64,
            w: f64,
            h: f64,
        }
        let written = Written::deserialize(deserializer)?;
        Ok(Frame::clamped(written.x, written.y, written.w, written.h))
    }
}

/// A part of a slide that its type draws, which a free layout places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS, JsonSchema)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum SlidePart {
    /// A billboard's title.
    Title,
    /// A billboard's or an explanation's text.
    Text,
    /// A question's text.
    Question,
    /// The slide's own picture or video (`Slide::picture`, `Slide::video`).
    Media,
    /// A question's answers, all together.
    Answers,
    /// A question's clock with its counts, the bar at its top.
    Timer,
    /// The question an explanation explains, with its right answers.
    Explained,
}

impl SlideType {
    /// The parts a slide of this type draws, which a free layout can place;
    /// none for a ranking, which the app lays out itself.
    pub fn parts(self) -> &'static [SlidePart] {
        use SlidePart::*;
        match self {
            SlideType::Billboard => &[Title, Media, Text],
            SlideType::Explanation => &[Explained, Media, Text],
            SlideType::Question => &[Timer, Question, Media, Answers],
            SlideType::EndOfRound | SlideType::Final => &[],
        }
    }

    /// Where a free layout that leaves `part` out draws it: a layout much
    /// like the type's own. None for a part the type does not draw.
    pub fn default_frame(self, part: SlidePart) -> Option<Frame> {
        use SlidePart::*;
        let frame = |x, y, w, h| Some(Frame { x, y, w, h });
        match (self, part) {
            (SlideType::Billboard, Title) => frame(140, 80, 1640, 240),
            (SlideType::Billboard, Media) => frame(360, 350, 1200, 470),
            (SlideType::Billboard, Text) => frame(140, 850, 1640, 170),
            (SlideType::Explanation, Explained) => frame(140, 60, 1640, 420),
            (SlideType::Explanation, Media) => frame(560, 500, 800, 300),
            (SlideType::Explanation, Text) => frame(140, 830, 1640, 190),
            (SlideType::Question, Timer) => frame(0, 0, 1920, 160),
            // All above y 910: the buzz bar (150 px) and the joker strip (96 px) slide in over the
            // stage's foot, with 20 px kept clear above them (slide.css, host/layout.ts).
            (SlideType::Question, Question) => frame(70, 180, 1780, 170),
            (SlideType::Question, Media) => frame(560, 365, 800, 260),
            (SlideType::Question, Answers) => frame(110, 640, 1700, 270),
            _ => None,
        }
    }
}

/// An object of a slide's free layout: a part of the slide in its frame,
/// or a picture or a text box of the layout's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, JsonSchema)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LayoutItem {
    #[serde(flatten)]
    pub frame: Frame,
    #[serde(flatten)]
    pub content: ItemContent,
}

/// What an object of a free layout is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, JsonSchema)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ItemContent {
    /// A part the slide's type draws (`SlideType::parts`). A part listed
    /// twice is drawn at its first place; one the type does not draw, or
    /// the slide does not have (media on a slide without a picture or a
    /// video), is not drawn.
    #[serde(rename_all = "camelCase")]
    Part { part: SlidePart },
    /// A picture of its own, drawn whole within its frame.
    #[serde(rename_all = "camelCase")]
    Picture {
        #[schemars(pattern(crate::media::MEDIA_PATTERN))]
        file: String,
    },
    /// A text box: its text in the theme's font, colour and size of a
    /// slide's text, kept to the left unless its style aligns it, with the
    /// box's own style over it, drawn smaller when it does not fit.
    #[serde(rename_all = "camelCase")]
    Text {
        #[serde(default)]
        #[schemars(length(max = crate::text_limits::MAX_SLIDE_TEXT_CHARS))]
        text: String,
        #[serde(default, skip_serializing_if = "TextStyle::is_empty", with = "crate::style::lenient_or_default")]
        #[schemars(with = "TextStyle")]
        #[ts(as = "TextStyle")]
        style: TextStyle,
    },
}

/// A free layout as `#[serde(with)]` module: an object that does not read
/// is left out rather than keeping the slide from reading
/// (`Problem::LayoutItemUnread` says so when the quiz is read).
pub(crate) mod lenient_items {
    use super::LayoutItem;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(items: &Option<Vec<LayoutItem>>, serializer: S) -> Result<S::Ok, S::Error> {
        items.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<LayoutItem>>, D::Error> {
        let written = Option::<serde_json::Value>::deserialize(deserializer)?;
        Ok(match written {
            Some(serde_json::Value::Array(items)) => Some(items.into_iter().filter_map(|item| serde_json::from_value(item).ok()).collect()),
            _ => None,
        })
    }

    /// Whether `item`, an object of a layout as its file has it, reads, so
    /// `deserialize` keeps it in its place among those that do.
    pub fn reads(item: &serde_json::Value) -> bool {
        LayoutItem::deserialize(item).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_frame_reads_rounded_and_within_the_stage() {
        let read = |value| serde_json::from_value::<Frame>(value).unwrap();
        assert_eq!(read(json!({ "x": 10.4, "y": 20.6, "w": 300, "h": 200 })), Frame { x: 10, y: 21, w: 300, h: 200 });
        // Too big, too small and far off the stage: brought back so part of it stays on.
        assert_eq!(read(json!({ "x": -5000, "y": 5000, "w": 9000, "h": 2 })), Frame { x: -1896, y: 1056, w: 1920, h: 24 });
        assert_eq!(read(json!({ "x": 1919, "y": -100, "w": 100, "h": 50 })), Frame { x: 1896, y: -26, w: 100, h: 50 });
        assert!(serde_json::from_value::<Frame>(json!({ "x": 1, "y": 2 })).is_err());
    }

    #[test]
    fn an_item_is_its_frame_and_what_it_is() {
        let item: LayoutItem = serde_json::from_value(json!({ "kind": "part", "part": "title", "x": 0, "y": 0, "w": 800, "h": 200 })).unwrap();
        assert_eq!(item, LayoutItem { frame: Frame { x: 0, y: 0, w: 800, h: 200 }, content: ItemContent::Part { part: SlidePart::Title } });
        let text = LayoutItem { frame: Frame { x: 5, y: 6, w: 70, h: 80 }, content: ItemContent::Text { text: "Ahoj".into(), style: TextStyle::default() } };
        // A text box's empty style is left out.
        assert_eq!(serde_json::to_value(&text).unwrap(), json!({ "x": 5, "y": 6, "w": 70, "h": 80, "kind": "text", "text": "Ahoj" }));
        assert_eq!(serde_json::from_value::<LayoutItem>(serde_json::to_value(&text).unwrap()).unwrap(), text);
    }

    #[test]
    fn every_part_a_type_draws_has_a_default_frame_on_the_stage() {
        for kind in SlideType::ALL {
            for &part in kind.parts() {
                let frame = kind.default_frame(part).unwrap();
                assert!(frame.x >= 0 && frame.y >= 0 && frame.x as u16 + frame.w <= STAGE_WIDTH && frame.y as u16 + frame.h <= STAGE_HEIGHT, "{kind:?} {part:?}");
            }
        }
        assert_eq!(SlideType::Billboard.default_frame(SlidePart::Answers), None);
    }
}
