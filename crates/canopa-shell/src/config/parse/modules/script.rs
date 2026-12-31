use ::kdl::KdlNode;

use super::super::actions;
use super::super::error::ParseCtx;
use super::super::fields;
use super::formats;
use crate::config::{CommandPolicy, ConfigResult, FormatConfig, ScriptConfig, ScriptMode, states};

pub(super) fn parse(
    node: &KdlNode,
    idx: usize,
    ctx: &ParseCtx,
    command_policy: &CommandPolicy,
) -> ConfigResult<ScriptConfig> {
    let Some(children) = node.children() else {
        return Err(ctx.child("command").node_err(
            node,
            "missing required parameter",
            Some("expected `command \"date\"` or `command { argv \"date\" }`".into()),
        ));
    };

    ctx.validate_child_schema(
        children,
        &[
            "type",
            "command",
            "interval",
            "stream",
            "actions",
            "format",
            "expanded-format",
            "horizontal-format",
            "content-rotation",
            "tooltip",
            "tooltip-id",
        ],
        &[
            "type",
            "command",
            "interval",
            "stream",
            "actions",
            "format",
            "expanded-format",
            "horizontal-format",
            "content-rotation",
            "tooltip",
            "tooltip-id",
        ],
    )?;

    let command_node = fields::field(children, ctx, "command").required_node(
        "missing required parameter",
        Some("expected `command \"date\"` or `command { argv \"date\" }`".into()),
    )?;
    let command =
        actions::parse_command_node_ctx(command_node, &ctx.child("command"), command_policy)?;

    let interval = fields::field(children, ctx, "interval")
        .optional()
        .help("use `interval 5` for a five-second polling interval")
        .u64_min(1);
    let streams = fields::field(children, ctx, "stream").optional().bool();
    let mode = match (streams.unwrap_or(false)?, interval.transpose()?) {
        (false, interval) => ScriptMode::Polled {
            interval: interval.unwrap_or(5),
        },
        (true, None) => ScriptMode::Streaming,
        (true, Some(_)) => {
            return Err(ctx.child("interval").node_err(
                node,
                "`interval` and `stream` cannot both be set",
                Some("a streaming command decides when to send an update".into()),
            ));
        }
    };

    let _ = idx;
    let allowed_states = match mode {
        ScriptMode::Polled { .. } => states::EMPTY,
        ScriptMode::Streaming => states::ANY,
    };
    let (mut format, tooltip) = formats::parse_format_and_tooltip_ctx(
        children,
        ctx,
        ScriptConfig::PLACEHOLDERS,
        allowed_states,
    )?;
    if mode == ScriptMode::Streaming && format == FormatConfig::default() {
        format = ScriptConfig::streaming_format();
    }
    let content_rotation = formats::parse_content_rotation_ctx(children, ctx)?;

    Ok(ScriptConfig {
        command,
        mode,
        format,
        content_rotation,
        tooltip,
    })
}

#[cfg(test)]
#[path = "script_tests.rs"]
mod script_tests;
