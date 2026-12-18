use super::ui_assets::UiAssets;
use gpui::AssetSource;

#[test]
fn selected_ui_icons_load_synchronously_without_unused_catalog_icons() {
    let assets = UiAssets;
    let icons = assets.list("icons/").unwrap();
    assert!(!icons.is_empty());
    assert!(icons.len() < gpui_kit::assets::IconName::ALL.len());
    for path in icons {
        let bytes = assets.load(path.as_ref()).unwrap()
            .unwrap_or_else(|| panic!("missing bundled icon {path}"));
        assert!(std::str::from_utf8(&bytes).unwrap().contains("<svg"), "invalid SVG {path}");
    }
    assert!(assets.load("icons/not-an-icon.svg").unwrap().is_none());
    assert!(assets.load("icons/accessibility.svg").unwrap().is_none());
    for path in ["icons/check.svg", "icons/chevron-down.svg", "icons/close.svg"] {
        assert!(assets.load(path).unwrap().is_some(), "missing control icon {path}");
    }
}
