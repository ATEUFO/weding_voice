use leptos::prelude::*;
use uuid::Uuid;
use wasm_bindgen::JsValue;

use crate::shared::models::{GuestMessageItem, MediaType, PublicConfigResponse};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestStep {
    InAppGate,
    Closed,
    Returning,
    Welcome,
    Name,
    Format,
    Permission,
    Record,
    Review,
    Upload,
    ThankYou,
}

impl GuestStep {
    /// Indice parmi les 4 points de progression (0..=3), ou None si hors parcours linéaire
    pub fn progress_dot(&self) -> Option<usize> {
        match self {
            GuestStep::Welcome | GuestStep::Returning => Some(0),
            GuestStep::Name => Some(1),
            GuestStep::Format | GuestStep::Permission | GuestStep::Record => Some(2),
            GuestStep::Review | GuestStep::Upload | GuestStep::ThankYou => Some(3),
            GuestStep::InAppGate | GuestStep::Closed => None,
        }
    }

    pub fn can_go_back(&self) -> bool {
        matches!(
            self,
            GuestStep::Name
                | GuestStep::Format
                | GuestStep::Permission
                | GuestStep::Review
        )
    }
}

#[derive(Clone, Copy)]
pub struct GuestContext {
    pub step: RwSignal<GuestStep>,
    pub config: RwSignal<Option<PublicConfigResponse>>,
    pub guest_slug: RwSignal<Option<String>>,
    pub guest_name: RwSignal<String>,
    pub relation: RwSignal<Option<String>>,
    pub honeypot: RwSignal<String>,
    pub media_type: RwSignal<MediaType>,
    pub theme_prompt: RwSignal<Option<String>>,
    pub replace_message_id: RwSignal<Option<Uuid>>,
    pub edit_token: RwSignal<Option<String>>,
    pub my_messages: RwSignal<Vec<GuestMessageItem>>,

    // Médias enregistrés ou importés
    pub preview_url: RwSignal<Option<String>>,
    pub recorded_mime: RwSignal<String>,
    pub recorded_size: RwSignal<i64>,
    pub recorded_duration: RwSignal<i32>,
    pub recorded_peaks: RwSignal<Vec<f32>>,
    pub last_sent_signed_url: RwSignal<Option<String>>,

    // Environnement & module JS paresseux
    pub recorder_mod: RwSignal<Option<JsValue>>,
    pub in_app_browser: RwSignal<Option<String>>,
    pub is_ios: RwSignal<bool>,
    pub is_android: RwSignal<bool>,
    pub android_intent_url: RwSignal<Option<String>>,
    pub browser_guide: RwSignal<String>,
    pub permission_error: RwSignal<Option<String>>, // "denied" | "not_found" | "unsupported"
    pub pending_draft_available: RwSignal<bool>,
}

impl GuestContext {
    pub fn new(slug: Option<String>) -> Self {
        let saved_name = local_storage_get("wedding_guest_name").unwrap_or_default();
        let saved_relation = local_storage_get("wedding_guest_relation").filter(|s| !s.is_empty());
        let saved_token = local_storage_get("wedding_guest_edit_token").filter(|s| s.len() == 64);

        Self {
            step: RwSignal::new(GuestStep::Welcome),
            config: RwSignal::new(None),
            guest_slug: RwSignal::new(slug),
            guest_name: RwSignal::new(saved_name),
            relation: RwSignal::new(saved_relation),
            honeypot: RwSignal::new(String::new()),
            media_type: RwSignal::new(MediaType::Audio),
            theme_prompt: RwSignal::new(None),
            replace_message_id: RwSignal::new(None),
            edit_token: RwSignal::new(saved_token),
            my_messages: RwSignal::new(Vec::new()),
            preview_url: RwSignal::new(None),
            recorded_mime: RwSignal::new("audio/webm".to_string()),
            recorded_size: RwSignal::new(0),
            recorded_duration: RwSignal::new(0),
            recorded_peaks: RwSignal::new(Vec::new()),
            last_sent_signed_url: RwSignal::new(None),
            recorder_mod: RwSignal::new(None),
            in_app_browser: RwSignal::new(None),
            is_ios: RwSignal::new(false),
            is_android: RwSignal::new(false),
            android_intent_url: RwSignal::new(None),
            browser_guide: RwSignal::new(String::new()),
            permission_error: RwSignal::new(None),
            pending_draft_available: RwSignal::new(false),
        }
    }

    pub fn save_name_to_storage(&self) {
        local_storage_set("wedding_guest_name", &self.guest_name.get_untracked());
        if let Some(rel) = self.relation.get_untracked() {
            local_storage_set("wedding_guest_relation", &rel);
        } else {
            local_storage_remove("wedding_guest_relation");
        }
    }

    pub fn go_back(&self) {
        let cur = self.step.get_untracked();
        let prev = match cur {
            GuestStep::Name => {
                if !self.my_messages.with_untracked(|m| m.is_empty()) {
                    GuestStep::Returning
                } else {
                    GuestStep::Welcome
                }
            }
            GuestStep::Format => GuestStep::Name,
            GuestStep::Permission => GuestStep::Format,
            GuestStep::Review => GuestStep::Format,
            _ => cur,
        };
        self.step.set(prev);
    }
}

pub fn local_storage_get(key: &str) -> Option<String> {
    web_sys::window()?.local_storage().ok()??.get_item(key).ok()?
}

pub fn local_storage_set(key: &str, val: &str) {
    if let Some(st) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = st.set_item(key, val);
    }
}

pub fn local_storage_remove(key: &str) {
    if let Some(st) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = st.remove_item(key);
    }
}
