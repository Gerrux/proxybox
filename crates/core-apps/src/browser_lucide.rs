//! Контуры Lucide 0.468.0. Лицензия лежит рядом с SVG.

pub(super) fn asset(name: &str) -> Option<&'static str> {
    Some(match name {
        "atom" => include_str!("../assets/browser-icons/lucide/atom.svg"),
        "orbit" => include_str!("../assets/browser-icons/lucide/orbit.svg"),
        "telescope" => include_str!("../assets/browser-icons/lucide/telescope.svg"),
        "flask_conical" => include_str!("../assets/browser-icons/lucide/flask-conical.svg"),
        "wind" => include_str!("../assets/browser-icons/lucide/wind.svg"),
        "zap" => include_str!("../assets/browser-icons/lucide/zap.svg"),
        "panels_top_left" => include_str!("../assets/browser-icons/lucide/panels-top-left.svg"),
        "box" => include_str!("../assets/browser-icons/lucide/box.svg"),
        "layers" => include_str!("../assets/browser-icons/lucide/layers.svg"),
        "grid2x2" => include_str!("../assets/browser-icons/lucide/grid-2x2.svg"),
        "code_xml" => include_str!("../assets/browser-icons/lucide/code-xml.svg"),
        "cpu" => include_str!("../assets/browser-icons/lucide/cpu.svg"),
        "flame" => include_str!("../assets/browser-icons/lucide/flame.svg"),
        "shield" => include_str!("../assets/browser-icons/lucide/shield.svg"),
        "lock_keyhole" => include_str!("../assets/browser-icons/lucide/lock-keyhole.svg"),
        "fingerprint" => include_str!("../assets/browser-icons/lucide/fingerprint.svg"),
        "globe" => include_str!("../assets/browser-icons/lucide/globe.svg"),
        "mountain" => include_str!("../assets/browser-icons/lucide/mountain.svg"),
        "leaf" => include_str!("../assets/browser-icons/lucide/leaf.svg"),
        "moon" => include_str!("../assets/browser-icons/lucide/moon.svg"),
        "sun" => include_str!("../assets/browser-icons/lucide/sun.svg"),
        "cloud" => include_str!("../assets/browser-icons/lucide/cloud.svg"),
        "waves" => include_str!("../assets/browser-icons/lucide/waves.svg"),
        "feather" => include_str!("../assets/browser-icons/lucide/feather.svg"),
        "star" => include_str!("../assets/browser-icons/lucide/star.svg"),
        "diamond" => include_str!("../assets/browser-icons/lucide/diamond.svg"),
        "hexagon" => include_str!("../assets/browser-icons/lucide/hexagon.svg"),
        _ => return None,
    })
}
