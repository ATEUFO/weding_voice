use std::collections::HashSet;

use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use uuid::Uuid;
use wasm_bindgen::JsCast;
use web_sys::HtmlAudioElement;

use crate::client::api;
use crate::client::state::toast::ToastState;
use crate::shared::models::{MediaType, Message, MessagePatchRequest};

#[derive(Clone, Copy)]
pub struct PlayerState {
    pub queue: RwSignal<Vec<Message>>,
    pub current_index: RwSignal<Option<usize>>,
    pub current_url: RwSignal<Option<String>>,
    pub next_preload_url: RwSignal<Option<String>>,
    pub is_playing: RwSignal<bool>,
    pub loading: RwSignal<bool>,
    pub current_time: RwSignal<f64>,
    pub duration: RwSignal<f64>,
    pub playback_rate: RwSignal<f64>,
    pub volume: RwSignal<f64>,
    pub continuous: RwSignal<bool>,
    pub video_modal_open: RwSignal<bool>,
    pub last_updated_message: RwSignal<Option<Message>>,
    marked_listened: RwSignal<HashSet<Uuid>>,
    request_nonce: RwSignal<u64>,
}

impl PlayerState {
    pub fn new() -> Self {
        Self {
            queue: RwSignal::new(Vec::new()),
            current_index: RwSignal::new(None),
            current_url: RwSignal::new(None),
            next_preload_url: RwSignal::new(None),
            is_playing: RwSignal::new(false),
            loading: RwSignal::new(false),
            current_time: RwSignal::new(0.0),
            duration: RwSignal::new(0.0),
            playback_rate: RwSignal::new(1.0),
            volume: RwSignal::new(0.9),
            continuous: RwSignal::new(true),
            video_modal_open: RwSignal::new(false),
            last_updated_message: RwSignal::new(None),
            marked_listened: RwSignal::new(HashSet::new()),
            request_nonce: RwSignal::new(0),
        }
    }

    pub fn current_message(&self) -> Option<Message> {
        let idx = self.current_index.get()?;
        self.queue.with(|q| q.get(idx).cloned())
    }

    pub fn play_message(&self, msg: Message, list: Vec<Message>, toast: ToastState) {
        let queue_list = if list.is_empty() { vec![msg.clone()] } else { list };
        let idx = queue_list
            .iter()
            .position(|m| m.id == msg.id)
            .unwrap_or(0);

        self.queue.set(queue_list.clone());
        self.current_index.set(Some(idx));
        self.load_and_play_index(idx, toast);
    }

    pub fn play_at_index(&self, idx: usize, toast: ToastState) {
        let len = self.queue.with(|q| q.len());
        if idx >= len {
            return;
        }
        self.current_index.set(Some(idx));
        self.load_and_play_index(idx, toast);
    }

    fn load_and_play_index(&self, idx: usize, toast: ToastState) {
        let Some(msg) = self.queue.with(|q| q.get(idx).cloned()) else {
            return;
        };
        let next_id = self.queue.with(|q| q.get(idx + 1).map(|m| m.id));

        let nonce = self.request_nonce.get_untracked() + 1;
        self.request_nonce.set(nonce);
        self.loading.set(true);
        self.current_time.set(0.0);
        self.duration.set(msg.duration_seconds as f64);
        self.next_preload_url.set(None);

        if msg.media_type == MediaType::Video {
            self.pause_audio_element();
            self.video_modal_open.set(true);
        } else {
            self.video_modal_open.set(false);
        }

        let this = *self;
        spawn_local(async move {
            match api::get_message_detail(msg.id).await {
                Ok(detail) => {
                    if this.request_nonce.get_untracked() != nonce {
                        return;
                    }
                    this.current_url.set(Some(detail.signed_url));
                    this.loading.set(false);
                    if msg.media_type == MediaType::Audio {
                        // Laisse Leptos mettre à jour src sur <audio>, puis lance la lecture
                        TimeoutFuture::new(40).await;
                        this.play_audio_element();
                    } else {
                        this.is_playing.set(true);
                    }

                    // Précharge uniquement les métadonnées du message suivant
                    if let Some(nid) = next_id
                        && let Ok(next_detail) = api::get_message_detail(nid).await
                        && this.request_nonce.get_untracked() == nonce
                    {
                        this.next_preload_url.set(Some(next_detail.signed_url));
                    }
                }
                Err(err) => {
                    this.loading.set(false);
                    this.is_playing.set(false);
                    toast.push_err(err.message);
                }
            }
        });
    }

    pub fn toggle_play_pause(&self) {
        let Some(msg) = self.current_message() else {
            return;
        };
        if msg.media_type == MediaType::Video {
            self.video_modal_open.set(true);
            return;
        }
        if let Some(el) = get_audio_el() {
            if el.paused() {
                let _ = el.play();
                self.is_playing.set(true);
            } else {
                let _ = el.pause();
                self.is_playing.set(false);
            }
        }
    }

    pub fn play_next(&self, toast: ToastState) {
        let Some(idx) = self.current_index.get_untracked() else {
            return;
        };
        let len = self.queue.with_untracked(|q| q.len());
        if idx + 1 < len {
            self.play_at_index(idx + 1, toast);
        } else {
            self.is_playing.set(false);
        }
    }

    pub fn play_prev(&self, toast: ToastState) {
        let Some(idx) = self.current_index.get_untracked() else {
            return;
        };
        if self.current_time.get_untracked() > 4.0
            && let Some(el) = get_audio_el()
        {
            el.set_current_time(0.0);
            self.current_time.set(0.0);
            return;
        }
        if idx > 0 {
            self.play_at_index(idx - 1, toast);
        }
    }

    pub fn on_ended(&self, toast: ToastState) {
        self.is_playing.set(false);
        if !self.continuous.get_untracked() {
            return;
        }
        let Some(idx) = self.current_index.get_untracked() else {
            return;
        };
        let len = self.queue.with_untracked(|q| q.len());
        if idx + 1 >= len {
            return;
        }
        let nonce = self.request_nonce.get_untracked();
        let this = *self;
        spawn_local(async move {
            // Courte pause de 1 seconde entre chaque vœu en lecture continue
            TimeoutFuture::new(1000).await;
            if this.request_nonce.get_untracked() == nonce {
                this.play_at_index(idx + 1, toast);
            }
        });
    }

    pub fn maybe_mark_listened(&self, elapsed_secs: f64) {
        if elapsed_secs < 3.0 {
            return;
        }
        let Some(msg) = self.current_message() else {
            return;
        };
        if msg.listened {
            return;
        }
        let already = self.marked_listened.with_untracked(|s| s.contains(&msg.id));
        if already {
            return;
        }
        self.marked_listened.update(|s| {
            s.insert(msg.id);
        });

        let this = *self;
        spawn_local(async move {
            if let Ok(updated) = api::patch_message(
                msg.id,
                MessagePatchRequest {
                    is_favorite: None,
                    tags: None,
                    private_note: None,
                    listened: Some(true),
                    status: None,
                },
            )
            .await
            {
                this.apply_message_update(updated);
            }
        });
    }

    pub fn apply_message_update(&self, updated: Message) {
        self.queue.update(|q| {
            if let Some(slot) = q.iter_mut().find(|m| m.id == updated.id) {
                *slot = updated.clone();
            }
        });
        self.last_updated_message.set(Some(updated));
    }

    pub fn set_speed(&self, rate: f64) {
        self.playback_rate.set(rate);
        if let Some(el) = get_audio_el() {
            el.set_playback_rate(rate);
        }
    }

    pub fn set_volume(&self, vol: f64) {
        let clamped = vol.clamp(0.0, 1.0);
        self.volume.set(clamped);
        if let Some(el) = get_audio_el() {
            el.set_volume(clamped);
        }
    }

    pub fn seek_to(&self, seconds: f64) {
        if let Some(el) = get_audio_el() {
            el.set_current_time(seconds.max(0.0));
            self.current_time.set(seconds.max(0.0));
        }
    }

    fn play_audio_element(&self) {
        if let Some(el) = get_audio_el() {
            el.set_playback_rate(self.playback_rate.get_untracked());
            el.set_volume(self.volume.get_untracked());
            let _ = el.play();
            self.is_playing.set(true);
        }
    }

    pub fn pause_audio_element(&self) {
        if let Some(el) = get_audio_el() {
            let _ = el.pause();
        }
        self.is_playing.set(false);
    }

    pub fn close_player(&self) {
        self.pause_audio_element();
        self.video_modal_open.set(false);
        self.current_index.set(None);
        self.current_url.set(None);
    }
}

impl Default for PlayerState {
    fn default() -> Self {
        Self::new()
    }
}

pub fn get_audio_el() -> Option<HtmlAudioElement> {
    let win = web_sys::window()?;
    let doc = win.document()?;
    let el = doc.get_element_by_id("global-audio-el")?;
    el.dyn_into::<HtmlAudioElement>().ok()
}
