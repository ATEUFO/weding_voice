use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlMediaElement;

use crate::client::components::icons::{
    IconDownload, IconPause, IconPlay, IconSkipBack, IconSkipForward, IconVolume, IconX,
};
use crate::client::components::waveform::WaveSurferDock;
use crate::client::state::player::PlayerState;
use crate::client::state::toast::ToastState;
use crate::shared::format::format_duration_short;
use crate::shared::models::MediaType;

#[component]
pub fn PlayerDock(player: PlayerState, toast: ToastState) -> impl IntoView {
    let speeds = [0.75, 1.0, 1.25, 1.5];

    let cycle_speed = move |_| {
        let cur = player.playback_rate.get_untracked();
        let idx = speeds
            .iter()
            .position(|&s| (s - cur).abs() < 0.01)
            .unwrap_or(1);
        let next = speeds[(idx + 1) % speeds.len()];
        player.set_speed(next);
    };

    view! {
        // Élément audio natif unique + préchargement discret uniquement pour le message suivant
        <audio
            id="global-audio-el"
            preload="metadata"
            src=move || {
                let is_audio = player
                    .current_message()
                    .map(|m| m.media_type == MediaType::Audio)
                    .unwrap_or(false);
                if is_audio {
                    player.current_url.get().unwrap_or_default()
                } else {
                    String::new()
                }
            }
            on:timeupdate=move |ev| {
                if let Some(target) = ev.target()
                    && let Ok(media) = target.dyn_into::<HtmlMediaElement>()
                {
                    let ct = media.current_time();
                    player.current_time.set(ct);
                    let dur = media.duration();
                    if dur.is_finite() && dur > 0.0 {
                        player.duration.set(dur);
                    }
                    player.maybe_mark_listened(ct);
                }
            }
            on:loadedmetadata=move |ev| {
                if let Some(target) = ev.target()
                    && let Ok(media) = target.dyn_into::<HtmlMediaElement>()
                {
                    let dur = media.duration();
                    if dur.is_finite() && dur > 0.0 {
                        player.duration.set(dur);
                    }
                }
            }
            on:play=move |_| player.is_playing.set(true)
            on:pause=move |_| player.is_playing.set(false)
            on:ended=move |_| player.on_ended(toast)
        ></audio>

        <audio
            id="next-preload-el"
            preload="metadata"
            src=move || player.next_preload_url.get().unwrap_or_default()
            style="display:none;"
        ></audio>

        // Barre de lecture fixe en bas (glass)
        <Show when=move || player.current_message().is_some()>
            <div class="player-dock glass-surface" role="region" aria-label="Lecteur audio global">
                <div style="min-width:0;">
                    <div style="font-weight:600;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">
                        {move || player.current_message().map(|m| m.guest_name).unwrap_or_default()}
                    </div>
                    <div style="font-size:0.82rem;color:var(--text-muted);display:flex;align-items:center;gap:0.5rem;">
                        <span>
                            {move || if player.loading.get() { "Chargement..." } else { "En écoute" }}
                        </span>
                        <label style="display:inline-flex;align-items:center;gap:0.25rem;cursor:pointer;">
                            <input
                                type="checkbox"
                                prop:checked=move || player.continuous.get()
                                on:change=move |ev| player.continuous.set(event_target_checked(&ev))
                            />
                            <span>"Enchaîner"</span>
                        </label>
                    </div>
                </div>

                <div class="player-controls">
                    <button
                        type="button"
                        class="icon-btn"
                        on:click=move |_| player.play_prev(toast)
                        aria-label="Message précédent"
                        title="Précédent (←)"
                    >
                        <IconSkipBack />
                    </button>
                    <button
                        type="button"
                        class="icon-btn"
                        style="background:var(--primary-btn);color:var(--primary-btn-text);border-color:var(--primary-btn);"
                        on:click=move |_| player.toggle_play_pause()
                        aria-label=move || if player.is_playing.get() { "Mettre en pause" } else { "Lire" }
                        title="Lecture / Pause (Espace)"
                    >
                        {move || if player.is_playing.get() {
                            view! { <IconPause /> }.into_any()
                        } else {
                            view! { <IconPlay /> }.into_any()
                        }}
                    </button>
                    <button
                        type="button"
                        class="icon-btn"
                        on:click=move |_| player.play_next(toast)
                        aria-label="Message suivant"
                        title="Suivant (→)"
                    >
                        <IconSkipForward />
                    </button>
                </div>

                <div class="player-wave-zone">
                    <WaveSurferDock player=player />
                    <div class="player-times">
                        <span>{move || format_duration_short(player.current_time.get())}</span>
                        <span>{move || format_duration_short(player.duration.get())}</span>
                    </div>
                </div>

                <div class="player-right">
                    <button
                        type="button"
                        class="btn btn-soft"
                        style="min-height:40px;padding:0.35rem 0.7rem;font-size:0.85rem;"
                        on:click=cycle_speed
                        aria-label="Vitesse de lecture"
                    >
                        {move || format!("{:.2}x", player.playback_rate.get()).replace(".00", "").replace("0x", "x")}
                    </button>

                    <div class="hide-xs" style="display:flex;align-items:center;gap:0.35rem;">
                        <IconVolume />
                        <input
                            type="range"
                            min="0"
                            max="1"
                            step="0.05"
                            style="width:74px;accent-color:var(--primary-btn);"
                            prop:value=move || format!("{:.2}", player.volume.get())
                            on:input=move |ev| {
                                if let Ok(v) = event_target_value(&ev).parse::<f64>() {
                                    player.set_volume(v);
                                }
                            }
                            aria-label="Volume"
                        />
                    </div>

                    <button
                        type="button"
                        class="icon-btn"
                        on:click=move |_| player.close_player()
                        aria-label="Fermer le lecteur"
                    >
                        <IconX />
                    </button>
                </div>
            </div>
        </Show>

        // Modale plein format pour les messages vidéo (glass)
        <Show when=move || player.video_modal_open.get()>
            <div
                class="modal-backdrop"
                role="dialog"
                aria-modal="true"
                aria-label="Lecteur vidéo"
                on:click=move |_| player.video_modal_open.set(false)
            >
                <div class="modal-card modal-wide glass-surface" on:click=move |ev| ev.stop_propagation()>
                    <div style="display:flex;align-items:center;justify-content:space-between;gap:1rem;margin-bottom:1rem;">
                        <div>
                            <h2 style="margin:0;">
                                {move || player.current_message().map(|m| m.guest_name).unwrap_or_default()}
                            </h2>
                            <div style="color:var(--text-muted);font-size:0.9rem;">
                                "Message vidéo"
                            </div>
                        </div>
                        <div style="display:flex;gap:0.5rem;">
                            <button
                                type="button"
                                class="btn btn-soft"
                                on:click=move |_| {
                                    if let Some(m) = player.current_message() {
                                        crate::client::api::trigger_single_download(m.id);
                                    }
                                }
                            >
                                <IconDownload />
                                <span>"Télécharger"</span>
                            </button>
                            <button
                                type="button"
                                class="icon-btn"
                                on:click=move |_| player.video_modal_open.set(false)
                                aria-label="Fermer la vidéo"
                            >
                                <IconX />
                            </button>
                        </div>
                    </div>

                    <Show
                        when=move || !player.loading.get() && player.current_url.get().is_some()
                        fallback=move || view! {
                            <div class="skeleton-block" style="height:340px;width:100%;"></div>
                        }
                    >
                        <video
                            controls
                            autoplay
                            src=move || player.current_url.get().unwrap_or_default()
                            style="width:100%;max-height:62vh;border-radius:16px;background:#14121F;"
                            on:timeupdate=move |ev| {
                                if let Some(target) = ev.target()
                                    && let Ok(media) = target.dyn_into::<HtmlMediaElement>()
                                {
                                    player.maybe_mark_listened(media.current_time());
                                }
                            }
                            on:ended=move |_| player.on_ended(toast)
                        ></video>
                    </Show>
                </div>
            </div>
        </Show>
    }
}
