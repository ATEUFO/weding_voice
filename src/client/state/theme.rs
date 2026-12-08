use leptos::prelude::*;
use wasm_bindgen::JsValue;

#[derive(Clone, Copy)]
pub struct ThemeState {
    pub mode: RwSignal<String>,    // "light" | "dark" | "auto"
    pub palette: RwSignal<String>, // "ivoire-rose" | "sauge-champagne" | "nuit-or"
}

impl ThemeState {
    pub fn init() -> Self {
        let (mode_val, palette_val) = read_stored_theme();
        let state = Self {
            mode: RwSignal::new(mode_val),
            palette: RwSignal::new(palette_val),
        };
        state.apply_to_dom();
        state
    }

    pub fn set_mode(&self, next_mode: &str) {
        self.mode.set(next_mode.to_string());
        if let Some(storage) = local_storage() {
            let _ = storage.set_item("wedding_theme_mode", next_mode);
        }
        self.apply_to_dom();
    }

    pub fn set_palette(&self, next_palette: &str) {
        self.palette.set(next_palette.to_string());
        if let Some(storage) = local_storage() {
            let _ = storage.set_item("wedding_palette", next_palette);
        }
        self.apply_to_dom();
    }

    pub fn toggle_light_dark(&self) {
        let resolved = self.resolved_theme();
        if resolved == "dark" {
            self.set_mode("light");
        } else {
            self.set_mode("dark");
        }
    }

    pub fn resolved_theme(&self) -> String {
        let mode = self.mode.get_untracked();
        resolve_mode(&mode)
    }

    pub fn apply_to_dom(&self) {
        let mode = self.mode.get_untracked();
        let palette = self.palette.get_untracked();
        let resolved = resolve_mode(&mode);

        if let Some(win) = web_sys::window()
            && let Some(doc) = win.document()
            && let Some(root) = doc.document_element()
        {
            let _ = root.set_attribute("data-theme", &resolved);
            let _ = root.set_attribute("data-theme-mode", &mode);
            let _ = root.set_attribute("data-palette", &palette);
        }

        // Met à jour la couleur de l'onde WaveSurfer si active
        if let Some(win) = web_sys::window()
            && let Ok(bridge) = js_sys::Reflect::get(&win, &JsValue::from_str("__weddingWaveSurfer"))
            && !bridge.is_undefined()
            && let Ok(fn_val) = js_sys::Reflect::get(&bridge, &JsValue::from_str("refreshTheme"))
            && let Ok(func) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(fn_val)
        {
            let _ = func.call0(&bridge);
        }
    }
}

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn read_stored_theme() -> (String, String) {
    let storage = local_storage();
    let mode = storage
        .as_ref()
        .and_then(|s| s.get_item("wedding_theme_mode").ok().flatten())
        .unwrap_or_else(|| "auto".to_string());
    let palette = storage
        .as_ref()
        .and_then(|s| s.get_item("wedding_palette").ok().flatten())
        .unwrap_or_else(|| "ivoire-rose".to_string());
    (mode, palette)
}

fn resolve_mode(mode: &str) -> String {
    match mode {
        "dark" => "dark".to_string(),
        "light" => "light".to_string(),
        _ => {
            let prefers_dark = web_sys::window()
                .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
                .map(|m| m.matches())
                .unwrap_or(false);
            if prefers_dark {
                "dark".to_string()
            } else {
                "light".to_string()
            }
        }
    }
}
