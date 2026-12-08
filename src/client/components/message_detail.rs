use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use uuid::Uuid;

use crate::client::api;
use crate::client::components::icons::{IconDownload, IconHeart, IconTrash, IconX};
use crate::client::state::player::PlayerState;
use crate::client::state::toast::ToastState;
use crate::shared::format::{format_date_fr, format_duration_hms, format_file_size};
use crate::shared::models::{
    Guest, MediaType, Message, MessagePatchRequest, MessageStatus,
};

const SUGGESTED_TAGS: &[&str] = &[
    "émouvant",
    "drôle",
    "famille",
    "amis",
    "souvenir",
    "musique",
];

#[component]
pub fn MessageDetailSheet(
    message_id: RwSignal<Option<Uuid>>,
    player: PlayerState,
    toast: ToastState,
    on_updated: Callback<Message>,
    on_trashed: Callback<Uuid>,
) -> impl IntoView {
    let loading = RwSignal::new(false);
    let message = RwSignal::new(Option::<Message>::None);
    let signed_url = RwSignal::new(Option::<String>::None);
    let guest = RwSignal::new(Option::<Guest>::None);

    let note_text = RwSignal::new(String::new());
    let note_status = RwSignal::new(String::new());
    let note_nonce = RwSignal::new(0u64);
    let custom_tag = RwSignal::new(String::new());

    Effect::new(move |_| {
        let Some(id) = message_id.get() else {
            message.set(None);
            signed_url.set(None);
            guest.set(None);
            return;
        };
        loading.set(true);
        note_status.set(String::new());
        spawn_local(async move {
            match api::get_message_detail(id).await {
                Ok(detail) => {
                    note_text.set(detail.message.private_note.clone());
                    message.set(Some(detail.message));
                    signed_url.set(Some(detail.signed_url));
                    guest.set(detail.guest);
                }
                Err(err) => {
                    toast.push_err(err.message);
                    message_id.set(None);
                }
            }
            loading.set(false);
        });
    });

    let save_note_debounced = move |new_val: String| {
        note_text.set(new_val.clone());
        let Some(m) = message.get_untracked() else {
            return;
        };
        let nonce = note_nonce.get_untracked() + 1;
        note_nonce.set(nonce);
        note_status.set("Enregistrement...".to_string());

        spawn_local(async move {
            TimeoutFuture::new(650).await;
            if note_nonce.get_untracked() != nonce {
                return;
            }
            match api::patch_message(
                m.id,
                MessagePatchRequest {
                    is_favorite: None,
                    tags: None,
                    private_note: Some(new_val),
                    listened: None,
                    status: None,
                },
            )
            .await
            {
                Ok(updated) => {
                    message.set(Some(updated.clone()));
                    player.apply_message_update(updated.clone());
                    on_updated.run(updated);
                    note_status.set("Enregistré ✓".to_string());
                }
                Err(err) => {
                    note_status.set("Erreur d'enregistrement".to_string());
                    toast.push_err(err.message);
                }
            }
        });
    };

    let apply_tags = move |next_tags: Vec<String>| {
        let Some(m) = message.get_untracked() else {
            return;
        };
        spawn_local(async move {
            match api::patch_message(
                m.id,
                MessagePatchRequest {
                    is_favorite: None,
                    tags: Some(next_tags),
                    private_note: None,
                    listened: None,
                    status: None,
                },
            )
            .await
            {
                Ok(updated) => {
                    message.set(Some(updated.clone()));
                    player.apply_message_update(updated.clone());
                    on_updated.run(updated);
                }
                Err(err) => toast.push_err(err.message),
            }
        });
    };

    let toggle_tag = move |tag: String| {
        let Some(m) = message.get_untracked() else {
            return;
        };
        let mut tags = m.tags;
        if let Some(pos) = tags.iter().position(|t| t.eq_ignore_ascii_case(&tag)) {
            tags.remove(pos);
        } else {
            tags.push(tag);
        }
        apply_tags(tags);
    };

    let add_custom_tag = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let val = custom_tag.get_untracked().trim().to_string();
        if val.is_empty() {
            return;
        }
        custom_tag.set(String::new());
        if let Some(m) = message.get_untracked() {
            let mut tags = m.tags;
            if !tags.iter().any(|t| t.eq_ignore_ascii_case(&val)) {
                tags.push(val);
                apply_tags(tags);
            }
        }
    };

    let toggle_fav = move |_| {
        let Some(m) = message.get_untracked() else {
            return;
        };
        let next = !m.is_favorite;
        spawn_local(async move {
            match api::patch_message(
                m.id,
                MessagePatchRequest {
                    is_favorite: Some(next),
                    tags: None,
                    private_note: None,
                    listened: None,
                    status: None,
                },
            )
            .await
            {
                Ok(updated) => {
                    message.set(Some(updated.clone()));
                    player.apply_message_update(updated.clone());
                    on_updated.run(updated);
                }
                Err(err) => toast.push_err(err.message),
            }
        });
    };

    let send_to_trash = move |_| {
        let Some(m) = message.get_untracked() else {
            return;
        };
        spawn_local(async move {
            match api::patch_message(
                m.id,
                MessagePatchRequest {
                    is_favorite: None,
                    tags: None,
                    private_note: None,
                    listened: None,
                    status: Some(MessageStatus::Trashed),
                },
            )
            .await
            {
                Ok(_) => {
                    toast.push_ok("Message déplacé vers la corbeille.");
                    message_id.set(None);
                    on_trashed.run(m.id);
                }
                Err(err) => toast.push_err(err.message),
            }
        });
    };

    view! {
        <Show when=move || message_id.get().is_some()>
            <div
                class="sheet-backdrop"
                role="dialog"
                aria-modal="true"
                aria-label="Détail du message"
                on:click=move |_| message_id.set(None)
            >
                <aside class="detail-sheet" on:click=move |ev| ev.stop_propagation()>
                    <div style="display:flex;align-items:center;justify-content:space-between;gap:0.75rem;">
                        <h2 style="font-size:1.75rem;">
                            {move || message.get().map(|m| m.guest_name).unwrap_or_else(|| "Détail du vœu".to_string())}
                        </h2>
                        <button type="button" class="icon-btn" on:click=move |_| message_id.set(None) aria-label="Fermer le panneau">
                            <IconX />
                        </button>
                    </div>

                    <Show
                        when=move || !loading.get()
                        fallback=move || view! {
                            <div style="display:flex;flex-direction:column;gap:0.85rem;">
                                <div class="skeleton-block" style="height:64px;width:100%;"></div>
                                <div class="skeleton-block" style="height:120px;width:100%;"></div>
                            </div>
                        }
                    >
                        {move || message.get().map(|m| {
                            let url = signed_url.get().unwrap_or_default();
                            let msg_id = m.id;
                            let is_fav = m.is_favorite;
                            let is_video = m.media_type == MediaType::Video;
                            let date_fmt = format_date_fr(m.created_at);
                            let dur_fmt = format_duration_hms(m.duration_seconds as i64);
                            let size_fmt = format_file_size(m.size_bytes);
                            let mime = m.original_mime_type.clone();
                            let prompt = m.theme_prompt.clone();
                            let active_tags = m.tags.clone();

                            view! {
                                <div style="display:flex;flex-direction:column;gap:1.15rem;">
                                    {prompt.map(|p| view! {
                                        <p style="margin:0;color:var(--text-muted);font-style:italic;font-family:var(--font-serif);font-size:1.1rem;">
                                            "« " {p} " »"
                                        </p>
                                    })}

                                    <div class="surface-card" style="padding:1rem;background:var(--surface-soft);">
                                        {if is_video {
                                            view! {
                                                <video
                                                    controls
                                                    preload="metadata"
                                                    src=url.clone()
                                                    style="width:100%;border-radius:12px;background:#14121F;max-height:280px;"
                                                    on:play=move |_| player.maybe_mark_listened(3.5)
                                                ></video>
                                            }.into_any()
                                        } else {
                                            view! {
                                                <audio
                                                    controls
                                                    preload="metadata"
                                                    src=url.clone()
                                                    style="width:100%;"
                                                    on:play=move |_| player.maybe_mark_listened(3.5)
                                                ></audio>
                                            }.into_any()
                                        }}
                                    </div>

                                    <div style="display:grid;grid-template-columns:repeat(2,1fr);gap:0.65rem;font-size:0.9rem;">
                                        <div class="surface-card" style="padding:0.75rem 0.9rem;">
                                            <div style="color:var(--text-muted);font-size:0.8rem;">"Date"</div>
                                            <div style="font-weight:600;">{date_fmt}</div>
                                        </div>
                                        <div class="surface-card" style="padding:0.75rem 0.9rem;">
                                            <div style="color:var(--text-muted);font-size:0.8rem;">"Durée"</div>
                                            <div style="font-weight:600;">{dur_fmt}</div>
                                        </div>
                                        <div class="surface-card" style="padding:0.75rem 0.9rem;">
                                            <div style="color:var(--text-muted);font-size:0.8rem;">"Taille"</div>
                                            <div style="font-weight:600;">{size_fmt}</div>
                                        </div>
                                        <div class="surface-card" style="padding:0.75rem 0.9rem;">
                                            <div style="color:var(--text-muted);font-size:0.8rem;">"Format"</div>
                                            <div style="font-weight:600;">{mime}</div>
                                        </div>
                                    </div>

                                    {move || guest.get().map(|g| view! {
                                        <div class="surface-card" style="padding:0.9rem 1rem;display:flex;flex-direction:column;gap:0.25rem;">
                                            <div style="font-size:0.82rem;color:var(--text-muted);">"Fiche invité associée"</div>
                                            <div style="font-weight:600;">{g.name}</div>
                                            <div style="font-size:0.88rem;color:var(--text-muted);">
                                                {g.email.unwrap_or_else(|| "Pas d'email".to_string())}
                                                " · "
                                                {g.phone.unwrap_or_else(|| "Pas de téléphone".to_string())}
                                            </div>
                                        </div>
                                    })}

                                    <div>
                                        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:0.4rem;">
                                            <label for="detail-note" style="font-weight:600;">"Note privée de montage"</label>
                                            <span style="font-size:0.82rem;color:var(--text-muted);">{move || note_status.get()}</span>
                                        </div>
                                        <textarea
                                            id="detail-note"
                                            class="textarea"
                                            placeholder="Ex. Garder à 0:32 pour le montage..."
                                            prop:value=move || note_text.get()
                                            on:input=move |ev| save_note_debounced(event_target_value(&ev))
                                        ></textarea>
                                    </div>

                                    <div>
                                        <div style="font-weight:600;margin-bottom:0.5rem;">"Tags"</div>
                                        <div style="display:flex;flex-wrap:wrap;gap:0.4rem;margin-bottom:0.65rem;">
                                            {SUGGESTED_TAGS.iter().map(|s| {
                                                let tag_str = (*s).to_string();
                                                let is_on = active_tags.iter().any(|t| t.eq_ignore_ascii_case(&tag_str));
                                                let label = tag_str.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=if is_on { "chip-btn is-active" } else { "chip-btn" }
                                                        on:click=move |_| toggle_tag(tag_str.clone())
                                                    >
                                                        {label}
                                                    </button>
                                                }
                                            }).collect_view()}
                                            {active_tags.iter().filter(|t| !SUGGESTED_TAGS.iter().any(|s| s.eq_ignore_ascii_case(t))).map(|t| {
                                                let tag_str = t.clone();
                                                let label = format!("{tag_str} ×");
                                                view! {
                                                    <button
                                                        type="button"
                                                        class="chip-btn is-active"
                                                        on:click=move |_| toggle_tag(tag_str.clone())
                                                    >
                                                        {label}
                                                    </button>
                                                }
                                            }).collect_view()}
                                        </div>
                                        <form on:submit=add_custom_tag style="display:flex;gap:0.5rem;">
                                            <input
                                                type="text"
                                                class="input"
                                                placeholder="Ajouter un tag personnalisé..."
                                                prop:value=move || custom_tag.get()
                                                on:input=move |ev| custom_tag.set(event_target_value(&ev))
                                            />
                                            <button type="submit" class="btn btn-soft">"Ajouter"</button>
                                        </form>
                                    </div>

                                    <div style="display:flex;flex-wrap:wrap;gap:0.65rem;padding-top:0.5rem;border-top:1px solid var(--border);">
                                        <button type="button" class="btn btn-primary" on:click=move |_| api::trigger_single_download(msg_id)>
                                            <IconDownload />
                                            <span>"Télécharger"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class=if is_fav { "btn btn-soft" } else { "btn btn-outline" }
                                            on:click=toggle_fav
                                        >
                                            <IconHeart filled=is_fav />
                                            <span>{if is_fav { "Favori" } else { "Mettre en favori" }}</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="btn btn-outline"
                                            style="color:var(--danger);border-color:rgba(181,82,74,0.4);"
                                            on:click=send_to_trash
                                        >
                                            <IconTrash />
                                            <span>"Corbeille"</span>
                                        </button>
                                    </div>
                                </div>
                            }
                        })}
                    </Show>
                </aside>
            </div>
        </Show>
    }
}
