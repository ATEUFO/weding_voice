use chrono::Utc;
use leptos::prelude::*;
use leptos::task::spawn_local;
use uuid::Uuid;

use crate::client::api;
use crate::client::components::icons::{IconRotateCcw, IconTrash, IconX};
use crate::client::components::shell::AdminShell;
use crate::client::components::skeletons::MessagesSkeleton;
use crate::client::state::toast::ToastState;
use crate::shared::format::{format_duration_hms, format_file_size, format_relative_date_fr};
use crate::shared::models::{Message, MessagePatchRequest, MessageQuery, MessageStatus};

#[component]
pub fn TrashPage() -> impl IntoView {
    let toast = expect_context::<ToastState>();

    let loading = RwSignal::new(true);
    let items = RwSignal::new(Vec::<Message>::new());
    let delete_target = RwSignal::new(Option::<Message>::None);
    let confirm_text = RwSignal::new(String::new());
    let deleting = RwSignal::new(false);

    let reload = move || {
        loading.set(true);
        spawn_local(async move {
            match api::list_messages(&MessageQuery {
                status: Some(MessageStatus::Trashed),
                per_page: Some(100),
                ..Default::default()
            })
            .await
            {
                Ok(res) => items.set(res.items),
                Err(err) => toast.push_err(err.message),
            }
            loading.set(false);
        });
    };

    Effect::new(move |_| {
        reload();
    });

    let restore_message = move |id: Uuid| {
        spawn_local(async move {
            match api::patch_message(
                id,
                MessagePatchRequest {
                    is_favorite: None,
                    tags: None,
                    private_note: None,
                    listened: None,
                    status: Some(MessageStatus::Active),
                },
            )
            .await
            {
                Ok(m) => {
                    toast.push_ok(format!("Le vœu de {} a été restauré.", m.guest_name));
                    items.update(|list| list.retain(|x| x.id != id));
                }
                Err(err) => toast.push_err(err.message),
            }
        });
    };

    let confirm_permanent_delete = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let Some(target) = delete_target.get_untracked() else {
            return;
        };
        if confirm_text.get_untracked().trim() != "SUPPRIMER" {
            toast.push_err("Veuillez taper exactement SUPPRIMER pour confirmer.");
            return;
        }
        deleting.set(true);
        spawn_local(async move {
            match api::delete_message_permanently(target.id, "SUPPRIMER").await {
                Ok(_) => {
                    toast.push_ok("Message et fichier supprimés définitivement.");
                    items.update(|list| list.retain(|x| x.id != target.id));
                    delete_target.set(None);
                    confirm_text.set(String::new());
                }
                Err(err) => toast.push_err(err.message),
            }
            deleting.set(false);
        });
    };

    view! {
        <AdminShell>
            <div class="page-header">
                <div>
                    <h1>"Corbeille"</h1>
                    <p class="page-subtitle">
                        "Les messages placés ici sont conservés 30 jours avant purge définitive du stockage."
                    </p>
                </div>
            </div>

            <Show when=move || !loading.get() fallback=move || view! { <MessagesSkeleton /> }>
                <Show
                    when=move || !items.with(|l| l.is_empty())
                    fallback=move || view! {
                        <div class="empty-state">
                            <p style="margin:0;font-size:1.05rem;">
                                "La corbeille est vide. Aucun souvenir en attente de suppression."
                            </p>
                        </div>
                    }
                >
                    <div class="messages-list">
                        <For
                            each=move || items.get()
                            key=|m| m.id
                            children=move |m| {
                                let mid = m.id;
                                let m_for_del = m.clone();
                                let now = Utc::now();
                                let trashed_at = m.trashed_at.unwrap_or(m.updated_at);
                                let days_elapsed = (now - trashed_at).num_days().max(0);
                                let days_left = (30 - days_elapsed).max(0);

                                view! {
                                    <article class="message-card">
                                        <div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:1rem;">
                                            <div>
                                                <div style="font-weight:600;font-size:1.05rem;">{m.guest_name.clone()}</div>
                                                <div class="msg-meta">
                                                    <span>{format_duration_hms(m.duration_seconds as i64)}</span>
                                                    <span>"·"</span>
                                                    <span>{format_file_size(m.size_bytes)}</span>
                                                    <span>"· Mis à la corbeille " {format_relative_date_fr(trashed_at, now)}</span>
                                                </div>
                                                <div style="margin-top:0.4rem;">
                                                    <span class="badge badge-danger">
                                                        {format!("Suppression auto dans {days_left} jour(s)")}
                                                    </span>
                                                </div>
                                            </div>

                                            <div style="display:flex;flex-wrap:wrap;gap:0.55rem;">
                                                <button
                                                    type="button"
                                                    class="btn btn-soft"
                                                    on:click=move |_| restore_message(mid)
                                                >
                                                    <IconRotateCcw />
                                                    <span>"Restaurer"</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn btn-danger"
                                                    on:click=move |_| {
                                                        confirm_text.set(String::new());
                                                        delete_target.set(Some(m_for_del.clone()));
                                                    }
                                                >
                                                    <IconTrash />
                                                    <span>"Supprimer définitivement"</span>
                                                </button>
                                            </div>
                                        </div>
                                    </article>
                                }
                            }
                        />
                    </div>
                </Show>
            </Show>

            // Modale de confirmation explicite ("SUPPRIMER")
            <Show when=move || delete_target.get().is_some()>
                <div
                    class="modal-backdrop"
                    role="dialog"
                    aria-modal="true"
                    aria-label="Confirmation de suppression définitive"
                    on:click=move |_| delete_target.set(None)
                >
                    <div class="modal-card glass-surface" on:click=move |ev| ev.stop_propagation()>
                        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:0.75rem;">
                            <h2 style="color:var(--danger);">"Suppression définitive"</h2>
                            <button type="button" class="icon-btn" on:click=move |_| delete_target.set(None) aria-label="Fermer">
                                <IconX />
                            </button>
                        </div>

                        <p style="margin-top:0;">
                            "Vous allez supprimer définitivement le vœu de "
                            <strong>{move || delete_target.get().map(|m| m.guest_name).unwrap_or_default()}</strong>
                            " ainsi que son fichier dans le bucket privé. Cette action est irréversible."
                        </p>

                        <form on:submit=confirm_permanent_delete style="display:flex;flex-direction:column;gap:0.9rem;">
                            <div>
                                <label for="delete-confirm-input" style="display:block;font-weight:600;margin-bottom:0.35rem;">
                                    "Tapez SUPPRIMER pour confirmer"
                                </label>
                                <input
                                    id="delete-confirm-input"
                                    type="text"
                                    class="input"
                                    placeholder="SUPPRIMER"
                                    prop:value=move || confirm_text.get()
                                    on:input=move |ev| confirm_text.set(event_target_value(&ev))
                                />
                            </div>
                            <div style="display:flex;justify-content:flex-end;gap:0.65rem;">
                                <button type="button" class="btn btn-outline" on:click=move |_| delete_target.set(None)>
                                    "Annuler"
                                </button>
                                <button
                                    type="submit"
                                    class="btn btn-danger"
                                    disabled=move || deleting.get() || confirm_text.get().trim() != "SUPPRIMER"
                                >
                                    "Supprimer définitivement"
                                </button>
                            </div>
                        </form>
                    </div>
                </div>
            </Show>
        </AdminShell>
    }
}
