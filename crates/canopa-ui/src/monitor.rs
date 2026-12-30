/// A monitor as people know it: its product name without the company's
/// legal suffix or a repeated brand, the laptop's own screen, or the kind of
/// connector when the monitor does not say what it is.
pub fn monitor_title(make: &str, model: &str, connector: &str) -> String {
    let kind = connector.split('-').next().unwrap_or_default();
    if matches!(kind, "eDP" | "LVDS" | "DSI") {
        return fl!("monitor-built-in");
    }
    // Nested and headless compositors draw into a window or memory.
    if make == "Smithay" || matches!(kind, "winit" | "headless" | "HEADLESS" | "WL" | "X11") {
        return fl!("monitor-virtual");
    }
    let make = make
        .trim()
        .trim_end_matches('.')
        .trim_end_matches(" Inc")
        .trim_end_matches(',')
        .trim_end_matches(" Corporation")
        .trim_end_matches(" Co., Ltd")
        .trim();
    let model = model.trim();
    let unknown = |value: &str| value.is_empty() || value.eq_ignore_ascii_case("unknown");
    let product = match (unknown(make), unknown(model)) {
        (true, true) => String::new(),
        (true, false) => model.to_owned(),
        (false, true) => make.to_owned(),
        // "Dell Inc. DELL U2720Q" reads "Dell U2720Q".
        (false, false) => {
            let model = model
                .strip_prefix(&make.to_uppercase())
                .or_else(|| model.strip_prefix(make))
                .map_or(model, str::trim_start);
            format!("{make} {model}")
        }
    };
    if !product.is_empty() {
        return product;
    }
    match kind {
        "HDMI" => fl!("monitor-hdmi"),
        "DP" => fl!("monitor-displayport"),
        _ => connector.to_owned(),
    }
}
