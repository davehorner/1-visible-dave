/// Rendering budgets affect preview pixels and cadence, never mesh/STL fidelity.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum RenderMode {
    #[default]
    Automatic,
    LowMemory,
    HighFps,
    Sharper,
}

pub struct Budget {
    pub max_edge: f32,
    pub frame_ms: u64,
}

impl RenderMode {
    pub const ALL: [Self; 4] = [Self::Automatic, Self::LowMemory, Self::HighFps, Self::Sharper];

    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::LowMemory => "Low memory",
            Self::HighFps => "High FPS",
            Self::Sharper => "Sharper preview",
        }
    }
    pub fn budget(self, phone: bool, views: usize) -> Budget {
        match self {
            Self::LowMemory => Budget { max_edge: 480., frame_ms: 100 },
            Self::HighFps => Budget { max_edge: 480., frame_ms: 33 },
            Self::Automatic if phone => Self::LowMemory.budget(false, views),
            Self::Automatic | Self::Sharper => Budget {
                max_edge: if views > 1 { 800. } else { 1000. },
                frame_ms: 50,
            },
        }
    }
    pub fn load() -> Self {
        #[cfg(target_family = "wasm")]
        return match browser::load().as_str() {
            "low-memory" => Self::LowMemory,
            "high-fps" => Self::HighFps,
            "sharper" => Self::Sharper,
            _ => Self::Automatic,
        };
        #[cfg(not(target_family = "wasm"))]
        Self::Automatic
    }
    pub fn save(self) {
        #[cfg(target_family = "wasm")]
        browser::save(match self {
            Self::Automatic => "auto",
            Self::LowMemory => "low-memory",
            Self::HighFps => "high-fps",
            Self::Sharper => "sharper",
        });
    }
}

#[cfg(target_family = "wasm")]
mod browser {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = r#"
    export function loadRenderMode() {
        try { return localStorage.getItem('visible-dave-render-mode-v1') || 'auto'; }
        catch (_) { return 'auto'; }
    }
    export function saveRenderMode(value) {
        try { localStorage.setItem('visible-dave-render-mode-v1', value); } catch (_) {}
    }
    "#)]
    extern "C" {
        #[wasm_bindgen(js_name = loadRenderMode)]
        pub fn load() -> String;
        #[wasm_bindgen(js_name = saveRenderMode)]
        pub fn save(value: &str);
    }
}
