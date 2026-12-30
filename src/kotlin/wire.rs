//! What gallery and its Kotlin side say to each other,
//! defined here for both: `just dev::wire` writes
//! Kotlin's `Wire.kt` from this file.
//!
//! No variant may be named after a Kotlin type:
//! `Int(i32)` would become `data class Int(val content: Int)`,
//! which holds itself, and compiles.

use serde::{Deserialize, Serialize};
use typeshare_annotation::typeshare;

/// A float as its bits, since JSON has neither NaN nor infinity.
macro_rules! as_bits {
    ($module:ident: $float:ty as $bits:ty) => {
        mod $module {
            use serde::{Deserialize as _, Deserializer, Serialize as _, Serializer};

            pub(super) fn serialize<S: Serializer>(
                float: &$float,
                serializer: S,
            ) -> Result<S::Ok, S::Error> {
                float.to_bits().cast_signed().serialize(serializer)
            }

            pub(super) fn deserialize<'de, D: Deserializer<'de>>(
                deserializer: D,
            ) -> Result<$float, D::Error> {
                let bits = <$bits>::deserialize(deserializer)?;
                Ok(<$float>::from_bits(bits.cast_unsigned()))
            }
        }
    };
}

as_bits!(f32_bits: f32 as i32);
as_bits!(f64_bits: f64 as i64);

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "content", deny_unknown_fields)]
pub(crate) enum Request {
    /// Compose a stage at a moment, and lay it out.
    Compose(Moment),
    /// Paint what a stage last laid out.
    Paint(Canvas),
    /// Let go of a stage that is drawn no more.
    Forget(u32),
    /// Load what any stage needs, ahead of the first.
    WarmUp,
    /// Draw new stages from another build of the module.
    /// Those there are stay on theirs.
    Reload(Classes),
}

/// What one build of the catalog's module came to.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Classes {
    /// The directories and jars it made.
    pub(crate) own: Vec<String>,
    /// The classes with a composable marked `@Embed`.
    pub(crate) facades: Vec<String>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "content", deny_unknown_fields)]
pub(crate) enum Reply {
    Composed(Layout),
    Done,
    Failed(Failure),
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Moment {
    /// The stage, whose composition
    /// and state outlive the frame.
    pub(crate) stage: u32,
    pub(crate) embed: String,
    pub(crate) args: Vec<Arg>,
    /// What egui gave the keys to,
    /// where that is not what last had them.
    pub(crate) focus: Option<Focus>,
    pub(crate) pointers: Vec<Pointed>,
    /// What was typed, once the pointer did all that.
    pub(crate) keys: Vec<Keyed>,
    /// Pixels to lay out in.
    pub(crate) room: Size,
    /// Whether the content takes only what it wants
    /// of the room's width, and any height.
    pub(crate) fit: bool,
    /// Pixels to a dp.
    pub(crate) scale: f32,
    pub(crate) seconds: f64,
    /// Whether animations run, rather
    /// than go straight to their end.
    pub(crate) animates: bool,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Size {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layout {
    pub(crate) size: Size,
    /// The composable's callbacks,
    /// each named for its parameter.
    pub(crate) callbacks: Vec<String>,
    /// Those that ran, in order.
    pub(crate) events: Vec<Event>,
    /// The addresses it asked to open, in order.
    pub(crate) links: Vec<String>,
    /// The text it last put on the clipboard, if it did.
    pub(crate) copied: Option<String>,
    /// What the pointer looks like over it.
    pub(crate) cursor: Cursor,
    /// Whether what was last painted
    /// no longer shows it.
    pub(crate) stale: bool,
    /// Whether a scroll landed
    /// on something that took it.
    pub(crate) scrolled: bool,
    /// Which of the keys something took, in order.
    pub(crate) taken: Vec<bool>,
    /// What has the keys now.
    pub(crate) focus: Focus,
    /// What is on the stage, unless
    /// that is still as it was last told.
    pub(crate) nodes: Option<Vec<Node>>,
    /// Seconds until there is more
    /// to draw, if there will be.
    pub(crate) wakes: Option<f64>,
}

/// The cursors Java has names for.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Cursor {
    Arrow,
    Crosshair,
    Caret,
    Wait,
    Hand,
    Move,
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Canvas {
    pub(crate) stage: u32,
    pub(crate) size: Size,
    pub(crate) target: Target,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "content", deny_unknown_fields)]
pub(crate) enum Target {
    Gl(Framebuffer),
    Vulkan(Image),
    /// The memory lent with the call,
    /// as premultiplied RGBA.
    Memory,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Framebuffer {
    /// The GL context it is in, by the number it was lent under.
    pub(crate) context: u32,
    pub(crate) name: u32,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Image {
    /// The Vulkan device it is on,
    /// by the number it was lent under.
    pub(crate) context: u32,
    /// Its `VkImage`.
    #[typeshare(serialized_as = "I54")]
    pub(crate) handle: i64,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Arg {
    pub(crate) name: String,
    pub(crate) value: Value,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Event {
    /// The callback's parameter.
    pub(crate) name: String,
    pub(crate) values: Vec<Value>,
}

/// What a composable takes and its callbacks are given.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "content", deny_unknown_fields)]
pub enum Value {
    Flag(bool),
    Whole(i32),
    /// All 64 bits: typeshare's name for it allows
    /// for languages that read numbers as doubles.
    Wide(#[typeshare(serialized_as = "I54")] i64),
    Real(
        #[serde(with = "f32_bits")]
        #[typeshare(serialized_as = "i32")]
        f32,
    ),
    Precise(
        #[serde(with = "f64_bits")]
        #[typeshare(serialized_as = "I54")]
        f64,
    ),
    /// A string, or the name of an enum's constant.
    Text(String),
    /// sRGB, as `0xAARRGGBB`.
    Colour(u32),
    /// Whatever the parameter's own default is.
    Default,
}

/// The pointer over a stage, in pixels from its top left.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "content", deny_unknown_fields)]
pub(crate) enum Pointed {
    Move(Spot),
    Down(Spot),
    Up(Spot),
    Leave,
    /// The button came up unseen, so nothing was clicked.
    Cancel,
    Scroll(Turn),
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Spot {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Turn {
    pub(crate) at: Spot,
    /// Notches of the wheel, right and down.
    pub(crate) by: Spot,
}

/// What on a stage has the keys.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "content", deny_unknown_fields)]
pub(crate) enum Focus {
    /// Nothing on it.
    Elsewhere,
    /// The node of this `id`.
    On(i32),
    /// Something that is no node,
    /// as is text that a drag selected.
    Whole,
}

/// What was typed on a stage that has the keys.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "content", deny_unknown_fields)]
pub(crate) enum Keyed {
    Down(Press),
    Up(Press),
    Typed(String),
    Copy,
    Cut,
    Paste(String),
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Press {
    /// egui's name for it.
    pub(crate) key: String,
    pub(crate) held: Vec<Held>,
}

/// The modifiers, as Java tells them apart.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Held {
    Ctrl,
    Meta,
    Alt,
    Shift,
}

/// What Compose's semantics tell of one component,
/// or of several they merge.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Node {
    /// Its own for as long as it is there.
    pub(crate) id: i32,
    pub(crate) role: Role,
    pub(crate) label: Option<String>,
    /// What it says beside its label.
    pub(crate) description: Option<String>,
    pub(crate) value: Option<String>,
    pub(crate) range: Option<Range>,
    pub(crate) toggled: Option<Toggled>,
    pub(crate) selected: Option<bool>,
    pub(crate) disabled: bool,
    /// Whether it is a field that only shows its text.
    pub(crate) fixed: bool,
    pub(crate) focusable: bool,
    pub(crate) bounds: Area,
    /// The part of `bounds` that
    /// what it is in doesn't clip.
    pub(crate) shown: Area,
    pub(crate) children: Vec<Node>,
}

/// AccessKit's roles that Compose has something for.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Role {
    Button,
    CheckBox,
    ComboBox,
    Dialog,
    Group,
    Heading,
    Image,
    Label,
    Link,
    PasswordInput,
    ProgressIndicator,
    RadioButton,
    Slider,
    Switch,
    Tab,
    TextInput,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Toggled {
    On,
    Off,
    Mixed,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Range {
    pub(crate) value: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
}

/// Pixels from the stage's top left.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Area {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

/// What a composable threw, or why it could not be called.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Failure {
    pub(crate) message: String,
    /// The nearest line that is no library's.
    pub(crate) file: Option<String>,
    pub(crate) line: Option<u32>,
    pub(crate) stack: Option<String>,
}
