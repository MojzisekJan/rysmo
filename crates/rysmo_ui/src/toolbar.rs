//! Toolbar placement shared by application hosts.
use crate::actions::Action;
use rysmo_tools::ToolKind;

/// Toolbar entries in display order.
pub enum Slot {
    Tool(ToolKind),
    Action(Action),
    Extents,
    Gap,
}

pub const LEFT_TOOLS: &[Slot] = &[
    Slot::Tool(ToolKind::Select),
    Slot::Tool(ToolKind::Eraser),
    Slot::Gap,
    Slot::Tool(ToolKind::Line),
    Slot::Tool(ToolKind::Freehand),
    Slot::Tool(ToolKind::Arc),
    Slot::Tool(ToolKind::Rectangle),
    Slot::Tool(ToolKind::Circle),
    Slot::Tool(ToolKind::Polygon),
    Slot::Gap,
    Slot::Tool(ToolKind::PushPull),
    Slot::Tool(ToolKind::Offset),
    Slot::Tool(ToolKind::FollowMe),
    Slot::Tool(ToolKind::PaintBucket),
    Slot::Gap,
    Slot::Tool(ToolKind::Move),
    Slot::Tool(ToolKind::Rotate),
    Slot::Tool(ToolKind::Scale),
    Slot::Action(Action::MakeComponent),
];
pub const TOP_TOOLS: &[Slot] = &[
    Slot::Tool(ToolKind::Orbit),
    Slot::Tool(ToolKind::Pan),
    Slot::Tool(ToolKind::Zoom),
    Slot::Tool(ToolKind::ZoomWindow),
    Slot::Extents,
    Slot::Tool(ToolKind::PositionCamera),
    Slot::Tool(ToolKind::LookAround),
    Slot::Tool(ToolKind::Walk),
    Slot::Gap,
    Slot::Tool(ToolKind::RotatedRectangle),
    Slot::Tool(ToolKind::ThreePointArc),
    Slot::Tool(ToolKind::CenterArc),
    Slot::Tool(ToolKind::Pie),
    Slot::Tool(ToolKind::TapeMeasure),
    Slot::Tool(ToolKind::Protractor),
    Slot::Tool(ToolKind::Axes),
    Slot::Tool(ToolKind::Dimension),
    Slot::Tool(ToolKind::Text),
    Slot::Action(Action::Text3d),
    Slot::Action(Action::SectionPlane),
    Slot::Gap,
    Slot::Action(Action::FromContours),
    Slot::Action(Action::TerrainGrid),
    Slot::Action(Action::Smoove),
    Slot::Action(Action::Drape),
    Slot::Action(Action::Stamp),
    Slot::Action(Action::AddDetail),
    Slot::Action(Action::FlipEdge),
];
