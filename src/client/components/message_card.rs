use chrono::Utc;
use leptos::prelude::*;
use uuid::Uuid;

use crate::client::api;
use crate::client::components::icons::{
    IconDownload, IconHeart, IconMic, IconPause, IconPlay, IconTrash, IconVideo,
};
use crate::client::components::waveform::MiniWaveform;
use crate::client::state::player::PlayerState;
use crate::client::state::toast::ToastState;
use crate::shared::format::{
    avatar_tone_index, format_duration_hms, format_relative_date_fr, initials_for_name,
};
use crate::shared::models::{MediaType, Message};

#[component]
pub fn MessageCard(
    message: Message,
    #[prop(default = 0)] index: usize,
    #[prop(default = false)] grid_mode: bool,
    #[prop(default = false)] show_checkbox: bool,
    selected: Signal<bool>,
    on_toggle_select: Callback<Uuid>,
    on_play: Callback<Message>,
    on_open_detail: Callback<Uuid>,
    on_toggle_fav: Callback<Message>,
    on_trash: Callback<Uuid>,
    player: PlayerState,
    #[allow(unused_variables)] toast: ToastState,
) -> impl IntoView {
    let msg_id = message.id;
    let is_current = Signal::derive(move || {
        player
            .current_message()
            .map(|m| m.id == msg_id)
            .unwrap_or(false)
    });
    let is_actively_playing = Signal::derive(move || is_current.get() && player.is_playing.get());

    let initials = initials_for_name(&message.guest_name);
    let tone = avatar_tone_index(&message.guest_name);
    let avatar_cls = format!("avatar-circle avatar-tone-{tone}");
    let duration_str = format_duration_hms(message.duration_seconds as i64);
    let date_str = format_relative_date_fr(message.created_at, Utc::now());
    let stagger_attr = if index < 12 {
        Some(index.to_string())
    } else {
        None
    };

    let msg_for_play = message.clone();
    let msg_for_fav = message.clone();
    let peaks = message.waveform_peaks.clone();
    let is_video = message.media_type == MediaType::Video;
    let is_fav = message.is_favorite;
    let is_new = !message.listened;
    let guest_name = message.guest_name.clone();
    let guest_name_check = guest_name.clone();
    let guest_name_play = guest_name.clone();
    let guest_name_dl = guest_name.clone();
    let tags = message.tags.clone();

    let card_class = move || {
        let mut cls = String::from("message-card");
        if is_actively_playing.get() {
            cls.push_str(" is-playing");
        }
        if selected.get() {
            cls.push_str(" is-selected");
        }
        cls
    };

    let play_btn_click = move |_| {
        if is_current.get_untracked() && !is_video {
            player.toggle_play_pause();
        } else {
            on_play.run(msg_for_play.clone());
        }
    };

    let fav_btn_click = move |_| {
        on_toggle_fav.run(msg_for_fav.clone());
    };

    let download_click = move |_| {
        api::trigger_single_download(msg_id);
    };

    if grid_mode {
        view! {
            <article class=card_class data-stagger=stagger_attr>
                <div class="message-grid-layout">
                    <div style="display:flex;align-items:flex-start;justify-content:space-between;gap:0.65rem;">
                        <div style="display:flex;align-items:center;gap:0.75rem;min-width:0;">
                            <Show when=move || show_checkbox>
                                <input
                                    type="checkbox"
                                    class="checkbox-touch"
                                    prop:checked=move || selected.get()
                                    on:change=move |_| on_toggle_select.run(msg_id)
                                    aria-label={format!("Sélectionner {}", guest_name_check.clone())}
                                />
                            </Show>
                            <span class=avatar_cls aria-hidden="true">{initials}</span>
                            <div style="min-width:0;">
                                <button
                                    type="button"
                                    class="msg-title-btn"
                                    on:click=move |_| on_open_detail.run(msg_id)
                                >
                                    {guest_name.clone()}
                                </button>
                                <div class="msg-meta">
                                    <span>{if is_video { "Vidéo" } else { "Audio" }}</span>
                                    <span>"·"</span>
                                    <span>{duration_str.clone()}</span>
                                    <span>"·"</span>
                                    <span>{date_str.clone()}</span>
                                </div>
                            </div>
                        </div>

                        <button
                            type="button"
                            class=if is_fav { "icon-btn fav-active" } else { "icon-btn" }
                            on:click=fav_btn_click
                            aria-label=if is_fav { "Retirer des favoris" } else { "Ajouter aux favoris" }
                            aria-pressed=is_fav.to_string()
                        >
                            <IconHeart filled=is_fav />
                        </button>
                    </div>

                    <div style="display:flex;flex-wrap:wrap;gap:0.35rem;align-items:center;">
                        <Show when=move || is_new>
                            <span class="badge badge-new">"Nouveau"</span>
                        </Show>
                        <span class="badge">
                            {if is_video { view! { <IconVideo /> }.into_any() } else { view! { <IconMic /> }.into_any() }}
                            {if is_video { "Vidéo" } else { "Vocal" }}
                        </span>
                        {tags.iter().take(3).map(|t| view! {
                            <span class="tag-pill">{t.clone()}</span>
                        }).collect_view()}
                    </div>

                    <MiniWaveform peaks=peaks />

                    <div style="display:flex;align-items:center;justify-content:space-between;gap:0.5rem;margin-top:auto;">
                        <button
                            type="button"
                            class="btn btn-primary"
                            style="flex:1;"
                            on:click=play_btn_click
                        >
                            {move || if is_actively_playing.get() {
                                view! { <IconPause /> <span>"Pause"</span> }.into_any()
                            } else {
                                view! { <IconPlay /> <span>"Écouter"</span> }.into_any()
                            }}
                        </button>
                        <button
                            type="button"
                            class="icon-btn"
                            on:click=download_click
                            aria-label={format!("Télécharger le message de {}", guest_name_dl)}
                            title="Télécharger"
                        >
                            <IconDownload />
                        </button>
                        <button
                            type="button"
                            class="icon-btn"
                            on:click=move |_| on_trash.run(msg_id)
                            aria-label="Mettre à la corbeille"
                            title="Mettre à la corbeille"
                        >
                            <IconTrash />
                        </button>
                    </div>
                </div>
            </article>
        }.into_any()
    } else {
        view! {
            <article class=card_class data-stagger=stagger_attr>
                <div class="message-row-layout">
                    <div style="display:flex;align-items:center;gap:0.65rem;">
                        <Show when=move || show_checkbox>
                            <input
                                type="checkbox"
                                class="checkbox-touch"
                                prop:checked=move || selected.get()
                                on:change=move |_| on_toggle_select.run(msg_id)
                                aria-label={format!("Sélectionner {}", guest_name_check)}
                            />
                        </Show>
                        <span class=avatar_cls aria-hidden="true">{initials}</span>
                    </div>

                    <button
                        type="button"
                        class="icon-btn"
                        style=move || if is_actively_playing.get() {
                            "background:var(--primary-btn);color:var(--primary-btn-text);border-color:var(--primary-btn);"
                        } else {
                            ""
                        }
                        on:click=play_btn_click
                        aria-label={
                            let gn = guest_name_play.clone();
                            move || if is_actively_playing.get() {
                                format!("Mettre en pause {}", gn)
                            } else {
                                format!("Lire le message de {}", gn)
                            }
                        }
                    >
                        {move || if is_actively_playing.get() {
                            view! { <IconPause /> }.into_any()
                        } else {
                            view! { <IconPlay /> }.into_any()
                        }}
                    </button>

                    <div style="min-width:0;">
                        <div style="display:flex;flex-wrap:wrap;align-items:center;gap:0.45rem;">
                            <button
                                type="button"
                                class="msg-title-btn"
                                on:click=move |_| on_open_detail.run(msg_id)
                            >
                                {guest_name.clone()}
                            </button>
                            <Show when=move || is_new>
                                <span class="badge badge-new">"Nouveau"</span>
                            </Show>
                        </div>
                        <div class="msg-meta">
                            <span style="display:inline-flex;align-items:center;gap:0.25rem;">
                                {if is_video { view! { <IconVideo /> }.into_any() } else { view! { <IconMic /> }.into_any() }}
                                {if is_video { "Vidéo" } else { "Audio" }}
                            </span>
                            <span>"·"</span>
                            <span>{duration_str}</span>
                            <span>"·"</span>
                            <span>{date_str}</span>
                            {tags.iter().take(2).map(|t| view! {
                                <span class="tag-pill">{t.clone()}</span>
                            }).collect_view()}
                        </div>
                    </div>

                    <MiniWaveform peaks=peaks />

                    <div style="display:flex;align-items:center;gap:0.4rem;">
                        <button
                            type="button"
                            class=if is_fav { "icon-btn fav-active" } else { "icon-btn" }
                            on:click=fav_btn_click
                            aria-label=if is_fav { "Retirer des favoris" } else { "Ajouter aux favoris" }
                            aria-pressed=is_fav.to_string()
                            title="Favori (F)"
                        >
                            <IconHeart filled=is_fav />
                        </button>
                        <button
                            type="button"
                            class="icon-btn"
                            on:click=download_click
                            aria-label="Télécharger ce message"
                            title="Télécharger (D)"
                        >
                            <IconDownload />
                        </button>
                        <button
                            type="button"
                            class="icon-btn"
                            on:click=move |_| on_trash.run(msg_id)
                            aria-label="Mettre à la corbeille"
                            title="Mettre à la corbeille"
                        >
                            <IconTrash />
                        </button>
                    </div>
                </div>
            </article>
        }.into_any()
    }
}
