use super::super::error::ParseCtx;
use super::formats;
use crate::config::{ConfigResult, KeyboardLayoutConfig};
use ::kdl::KdlNode;

pub(super) fn parse_ctx(node: &KdlNode, ctx: &ParseCtx) -> ConfigResult<KeyboardLayoutConfig> {
    let Some(children) = node.children() else {
        return Ok(KeyboardLayoutConfig::default());
    };
    let fields = &[
        "type",
        "actions",
        "tooltip",
        "tooltip-id",
        "format",
        "expanded-format",
        "horizontal-format",
        "content-rotation",
    ];
    ctx.validate_child_schema(children, fields, fields)?;
    let (format, tooltip) =
        formats::parse_format_and_tooltip_ctx(children, ctx, &["icon", "value", "label"], &[])?;
    Ok(KeyboardLayoutConfig {
        format,
        tooltip,
        content_rotation: formats::parse_content_rotation_ctx(children, ctx)?,
    })
}
