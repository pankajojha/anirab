//! Client-side islands.
//!
//! Pages are pre-rendered to static HTML. Interactive parts are marked with
//! `data-island="<name>"`; the WASM client (`src/main.rs`) finds each marked
//! element and mounts the matching Dioxus component into it. `/assets/boot.js`
//! only loads the WASM bundle on pages that contain an island.
//!
//! Islands are registered here by later tasks (maps, price cells, explorer).

use dioxus::prelude::*;

/// Attribute that marks an island mount point.
pub const ISLAND_ATTR: &str = "data-island";

/// Root component of an island.
pub type IslandRoot = fn() -> Element;

/// Looks up the root component for an island name.
pub fn island_component(name: &str) -> Option<IslandRoot> {
    // Entries are added by tasks 8.3, 8.4, 8.7, 8.10, 8.11.
    const REGISTRY: &[(&str, IslandRoot)] = &[
        (crate::prices::PRICE_CELL_ISLAND, crate::prices::price_cell_island),
        (crate::prices::LOWEST_PRICE_ISLAND, crate::prices::lowest_price_island),
        (crate::map::WORLD_MAP_ISLAND, crate::map::world_map_island),
        (crate::map::COUNTRY_MAP_ISLAND, crate::map::country_map_island),
        (crate::map::ROUTE_MAP_ISLAND, crate::map::route_map_island),
        (crate::pages::deals::DEALS_LIST_ISLAND, crate::pages::deals::deals_list_island),
        (crate::pages::trains::TRAIN_EXPLORER_ISLAND, crate::pages::trains::train_explorer_island),
    ];
    REGISTRY.iter().find(|(n, _)| *n == name).map(|(_, root)| *root)
}

/// Attribute marking pre-rendered fallback content inside an island. Marked
/// children are removed when the island mounts, so the live component
/// replaces them instead of rendering next to them.
pub const FALLBACK_ATTR: &str = "data-island-fallback";

/// Attributes of an island's mount element, provided to the island root as
/// root context by [`mount_all`] (for example `data-route`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IslandAttrs(pub std::collections::BTreeMap<String, String>);

impl IslandAttrs {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }
}

/// The current island's mount-element attributes (empty outside an island).
pub fn use_island_attrs() -> IslandAttrs {
    use_hook(|| try_consume_context::<IslandAttrs>().unwrap_or_default())
}

/// Collects an element's attributes and removes its fallback children. WASM only.
#[cfg(target_arch = "wasm32")]
fn prepare_mount(el: &web_sys::Element) -> IslandAttrs {
    let mut attrs = std::collections::BTreeMap::new();
    for name in el.get_attribute_names().iter().filter_map(|n| n.as_string()) {
        if let Some(value) = el.get_attribute(&name) {
            attrs.insert(name, value);
        }
    }
    if let Ok(fallbacks) = el.query_selector_all(&format!(":scope > [{FALLBACK_ATTR}]")) {
        use wasm_bindgen::JsCast;
        for i in 0..fallbacks.length() {
            if let Some(f) = fallbacks.item(i).and_then(|n| n.dyn_into::<web_sys::Element>().ok()) {
                f.remove();
            }
        }
    }
    IslandAttrs(attrs)
}

/// Mounts every island in the current document. WASM only.
#[cfg(target_arch = "wasm32")]
pub fn mount_all() {
    use wasm_bindgen::JsCast;

    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Ok(nodes) = document.query_selector_all(&format!("[{ISLAND_ATTR}]")) else {
        return;
    };
    for i in 0..nodes.length() {
        let Some(el) = nodes.item(i).and_then(|n| n.dyn_into::<web_sys::Element>().ok()) else {
            continue;
        };
        let Some(name) = el.get_attribute(ISLAND_ATTR) else { continue };
        let Some(root) = island_component(&name) else { continue };
        let vdom = VirtualDom::new(root).with_root_context(prepare_mount(&el));
        dioxus::web::launch::launch_virtual_dom(vdom, dioxus::web::Config::new().rootelement(el));
    }
}
