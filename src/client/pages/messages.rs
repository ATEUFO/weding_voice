use std::collections::HashSet;

use chrono::Utc;
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_query_map;
use uuid::Uuid;

use crate::client::api;
use crate::client::components::icons::{
    IconDownload, IconGrid, IconList, IconSearch, IconX,
};
use crate::client::components::message_card::MessageCard;
use crate::client::components::message_detail::MessageDetailSheet;
use crate::client::components::selection_bar::SelectionBar;
use crate::client::components::shell::AdminShell;
use crate::client::components::skeletons::MessagesSkeleton;
use crate::client::state::player::PlayerState;
use crate::client::state::toast::ToastState;
use crate::shared::format::format_date_fr;
use crate::shared::models::{
    BulkActionKind, BulkMessageRequest, Message, MessagePatchRequest, MessageQuery, MessageSort,
    MessageStatus, WeddingConfig, ZipDownloadRequest, ZipScope,
};

#[component]
pub fn MessagesPage() -> impl IntoView {
    let player = expect_context::<PlayerState>();
    let toast = expect_context::<ToastState>();
    let query_map = use_query_map();

    let initial_filter = query_map
        .with_untracked(|m| m.get("filter"))
        .unwrap_or_else(|| "all".to_string());

    let loading = RwSignal::new(true);
    let loading_more = RwSignal::new(false);
    let messages = RwSignal::new(Vec::<Message>::new());
    let total_count = RwSignal::new(0usize);
    let has_more = RwSignal::new(false);
    let available_tags = RwSignal::new(Vec::<String>::new());
    let current_page = RwSignal::new(1usize);

    let grid_mode = RwSignal::new(false);
    let search_input = RwSignal::new(String::new());
    let debounced_search = RwSignal::new(String::new());
    let search_nonce = RwSignal::new(0u64);

    let filter_kind = RwSignal::new(initial_filter);
    let filter_tag = RwSignal::new(String::new());
    let date_from = RwSignal::new(String::new());
    let date_to = RwSignal::new(String::new());
    let sort_by = RwSignal::new(MessageSort::Newest);

    let selected_ids = RwSignal::new(HashSet::<Uuid>::new());
    let detail_id = RwSignal::new(Option::<Uuid>::None);
    let config = RwSignal::new(Option::<WeddingConfig>::None);

    // Modale ZIP
    let zip_modal_open = RwSignal::new(false);
    let zip_scope = RwSignal::new(ZipScope::All);
    let zip_audio_only = RwSignal::new(false);
    let zip_busy = RwSignal::new(false);

    // Fenêtre virtuelle simple si > 100 éléments chargés
    let window_start = RwSignal::new(0usize);

    Effect::new(move |_| {
        spawn_local(async move {
            if let Ok(cfg) = api::get_config().await {
                config.set(Some(cfg));
            }
        });
    });

    let fetch_page = move |page: usize, append: bool| {
        if append {
            loading_more.set(true);
        } else {
            loading.set(true);
        }

        let query = MessageQuery {
            status: Some(MessageStatus::Active),
            search: Some(debounced_search.get_untracked()),
            filter: Some(filter_kind.get_untracked()),
            tag: Some(filter_tag.get_untracked()),
            date_from: Some(date_from.get_untracked()),
            date_to: Some(date_to.get_untracked()),
            sort: Some(sort_by.get_untracked()),
            page: Some(page),
            per_page: Some(30),
        };

        spawn_local(async move {
            match api::list_messages(&query).await {
                Ok(res) => {
                    if append {
                        messages.update(|list| list.extend(res.items));
                    } else {
                        messages.set(res.items);
                        window_start.set(0);
                    }
                    total_count.set(res.total);
                    has_more.set(res.has_more);
                    current_page.set(res.page);
                    if !res.available_tags.is_empty() {
                        available_tags.set(res.available_tags);
                    }
                }
                Err(err) => toast.push_err(err.message),
            }
            loading.set(false);
            loading_more.set(false);
        });
    };

    // Relance la requête à chaque changement de filtre / tri / recherche debouncée
    Effect::new(move |_| {
        let _ = debounced_search.get();
        let _ = filter_kind.get();
        let _ = filter_tag.get();
        let _ = date_from.get();
        let _ = date_to.get();
        let _ = sort_by.get();
        fetch_page(1, false);
    });

    // Synchronisation des mises à jour depuis le lecteur global (ex: listened après 3s, favori via 'F')
    Effect::new(move |_| {
        if let Some(updated) = player.last_updated_message.get() {
            messages.update(|list| {
                if let Some(slot) = list.iter_mut().find(|m| m.id == updated.id) {
                    *slot = updated;
                }
            });
        }
    });

    let on_search_input = move |val: String| {
        search_input.set(val.clone());
        let nonce = search_nonce.get_untracked() + 1;
        search_nonce.set(nonce);
        spawn_local(async move {
            TimeoutFuture::new(250).await;
            if search_nonce.get_untracked() == nonce {
                debounced_search.set(val);
            }
        });
    };

    let toggle_select = Callback::new(move |id: Uuid| {
        selected_ids.update(|set| {
            if !set.remove(&id) {
                set.insert(id);
            }
        });
    });

    let toggle_select_all = move |_| {
        let all_ids: Vec<Uuid> = messages.with_untracked(|l| l.iter().map(|m| m.id).collect());
        let all_checked = !all_ids.is_empty()
            && selected_ids.with_untracked(|s| all_ids.iter().all(|id| s.contains(id)));
        selected_ids.update(|s| {
            if all_checked {
                s.clear();
            } else {
                for id in all_ids {
                    s.insert(id);
                }
            }
        });
    };

    let selected_count = Signal::derive(move || {
        if zip_modal_open.get() {
            0
        } else {
            selected_ids.with(|s| s.len())
        }
    });

    let run_bulk = move |action: BulkActionKind, tag: Option<String>, success_msg: &'static str| {
        let ids: Vec<Uuid> = selected_ids.with_untracked(|s| s.iter().copied().collect());
        if ids.is_empty() {
            return;
        }
        spawn_local(async move {
            match api::bulk_messages(BulkMessageRequest { ids, action, tag }).await {
                Ok(res) => {
                    toast.push_ok(format!("{success_msg} ({})", res.updated_count));
                    selected_ids.set(HashSet::new());
                    fetch_page(1, false);
                }
                Err(err) => toast.push_err(err.message),
            }
        });
    };

    let open_zip_modal = move |scope: ZipScope| {
        zip_scope.set(scope);
        zip_modal_open.set(true);
    };

    let start_zip_download = move |_| {
        if zip_busy.get_untracked() {
            return;
        }
        zip_busy.set(true);
        let scope = zip_scope.get_untracked();
        let ids: Vec<Uuid> = selected_ids.with_untracked(|s| s.iter().copied().collect());
        let audio_only = zip_audio_only.get_untracked();
        toast.push_ok("Génération du ZIP en streaming...");

        spawn_local(async move {
            match api::download_zip_archive(ZipDownloadRequest {
                scope,
                ids,
                audio_only,
            })
            .await
            {
                Ok(name) => {
                    toast.push_ok(format!("Archive prête : {name}"));
                    zip_modal_open.set(false);
                }
                Err(err) => toast.push_err(err.message),
            }
            zip_busy.set(false);
        });
    };

    let is_surprise_active = move || {
        config
            .get()
            .and_then(|c| c.surprise_until)
            .map(|until| until > Utc::now())
            .unwrap_or(false)
    };

    let visible_messages = Signal::derive(move || {
        messages.with(|list| {
            if list.len() > 100 {
                let start = window_start.get().min(list.len().saturating_sub(60));
                let end = (start + 80).min(list.len());
                list[start..end].to_vec()
            } else {
                list.clone()
            }
        })
    });

    view! {
        <AdminShell>
            <div class="page-header">
                <div>
                    <h1>"Vœux reçus"</h1>
                    <p class="page-subtitle">
                        {move || {
                            let total = total_count.get();
                            if total == 0 {
                                "Vos messages audio et vidéo".to_string()
                            } else if total == 1 {
                                "1 message précieux".to_string()
                            } else {
                                format!("{total} messages précieux prêts pour le montage")
                            }
                        }}
                    </p>
                </div>

                <div style="display:flex;flex-wrap:wrap;gap:0.65rem;align-items:center;">
                    <button
                        type="button"
                        class="btn btn-soft"
                        on:click=move |_| open_zip_modal(ZipScope::Favorites)
                    >
                        <IconDownload />
                        <span>"ZIP Favoris"</span>
                    </button>
                    <button
                        type="button"
                        class="btn btn-primary"
                        on:click=move |_| open_zip_modal(ZipScope::All)
                    >
                        <IconDownload />
                        <span>"Tout télécharger (ZIP)"</span>
                    </button>
                </div>
            </div>

            <Show
                when=move || !is_surprise_active()
                fallback=move || {
                    let until_label = config
                        .get()
                        .and_then(|c| c.surprise_until)
                        .map(format_date_fr)
                        .unwrap_or_default();
                    view! {
                        <div class="empty-state">
                            <h2>"Mode surprise activé"</h2>
                            <p style="max-width:520px;margin:0.5rem auto 0;">
                                "La liste des vœux reste scellée jusqu'au "
                                <strong>{until_label}</strong>
                                ". Vous pourrez la déverrouiller à tout moment dans les paramètres."
                            </p>
                        </div>
                    }
                }
            >
                <section class="toolbar-panel" aria-label="Recherche, filtres et tri">
                    <div class="toolbar-top">
                        <div class="search-box">
                            <IconSearch />
                            <input
                                type="search"
                                class="input"
                                placeholder="Rechercher un invité, un tag ou une note..."
                                aria-label="Rechercher un message par nom"
                                prop:value=move || search_input.get()
                                on:input=move |ev| on_search_input(event_target_value(&ev))
                            />
                        </div>

                        <select
                            class="select"
                            style="width:auto;min-width:190px;"
                            aria-label="Trier les messages"
                            prop:value=move || sort_by.get().as_str().to_string()
                            on:change=move |ev| {
                                sort_by.set(MessageSort::from_str_param(&event_target_value(&ev)));
                            }
                        >
                            <option value="newest">"Plus récents"</option>
                            <option value="oldest">"Plus anciens"</option>
                            <option value="longest">"Plus longs"</option>
                            <option value="shortest">"Plus courts"</option>
                            <option value="alphabetical">"Ordre alphabétique"</option>
                        </select>

                        <div style="display:flex;gap:0.35rem;" role="group" aria-label="Mode d'affichage">
                            <button
                                type="button"
                                class=move || if !grid_mode.get() { "icon-btn is-active" } else { "icon-btn" }
                                on:click=move |_| grid_mode.set(false)
                                aria-label="Vue liste"
                                title="Vue liste"
                            >
                                <IconList />
                            </button>
                            <button
                                type="button"
                                class=move || if grid_mode.get() { "icon-btn is-active" } else { "icon-btn" }
                                on:click=move |_| grid_mode.set(true)
                                aria-label="Vue grille"
                                title="Vue grille"
                            >
                                <IconGrid />
                            </button>
                        </div>
                    </div>

                    <div class="filter-chips" role="group" aria-label="Filtres rapides">
                        {[
                            ("all", "Tous"),
                            ("unlistened", "Non écoutés"),
                            ("favorites", "Favoris"),
                            ("audio", "Audio"),
                            ("video", "Vidéo"),
                        ]
                        .into_iter()
                        .map(|(val, label)| {
                            let val_str = val.to_string();
                            let val_cmp = val.to_string();
                            view! {
                                <button
                                    type="button"
                                    class=move || if filter_kind.get() == val_cmp { "chip-btn is-active" } else { "chip-btn" }
                                    on:click=move |_| filter_kind.set(val_str.clone())
                                >
                                    {label}
                                </button>
                            }
                        })
                        .collect_view()}

                        <select
                            class="select"
                            style="width:auto;min-width:140px;min-height:40px;"
                            aria-label="Filtrer par tag"
                            prop:value=move || filter_tag.get()
                            on:change=move |ev| filter_tag.set(event_target_value(&ev))
                        >
                            <option value="">"Tous les tags"</option>
                            <For
                                each=move || available_tags.get()
                                key=|t| t.clone()
                                children=move |t| {
                                    let val = t.clone();
                                    view! { <option value=val>{t}</option> }
                                }
                            />
                        </select>

                        <input
                            type="date"
                            class="input"
                            style="width:auto;min-height:40px;"
                            aria-label="Date de début"
                            prop:value=move || date_from.get()
                            on:change=move |ev| date_from.set(event_target_value(&ev))
                        />
                        <input
                            type="date"
                            class="input"
                            style="width:auto;min-height:40px;"
                            aria-label="Date de fin"
                            prop:value=move || date_to.get()
                            on:change=move |ev| date_to.set(event_target_value(&ev))
                        />

                        <label style="margin-left:auto;display:inline-flex;align-items:center;gap:0.45rem;cursor:pointer;min-height:44px;font-size:0.92rem;">
                            <input
                                type="checkbox"
                                class="checkbox-touch"
                                prop:checked=move || {
                                    let len = messages.with(|l| l.len());
                                    len > 0 && selected_ids.with(|s| s.len() >= len)
                                }
                                on:change=toggle_select_all
                            />
                            <span>"Tout sélectionner"</span>
                        </label>
                    </div>
                </section>

                <Show when=move || !loading.get() fallback=move || view! { <MessagesSkeleton /> }>
                    <Show
                        when=move || !messages.with(|l| l.is_empty())
                        fallback=move || view! {
                            <div class="empty-state">
                                <p style="font-size:1.1rem;margin:0 0 0.75rem;">
                                    "Aucun message pour l'instant, vos proches y travaillent 💌"
                                </p>
                                <button
                                    type="button"
                                    class="btn btn-soft"
                                    on:click=move |_| {
                                        search_input.set(String::new());
                                        debounced_search.set(String::new());
                                        filter_kind.set("all".to_string());
                                        filter_tag.set(String::new());
                                        date_from.set(String::new());
                                        date_to.set(String::new());
                                    }
                                >
                                    "Réinitialiser les filtres"
                                </button>
                            </div>
                        }
                    >
                        <Show when=move || { messages.with(|l| l.len() > 100) }>
                            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:0.75rem;padding:0.65rem 1rem;background:var(--surface);border:1px solid var(--border);border-radius:var(--radius-md);">
                                <span style="font-size:0.9rem;color:var(--text-muted);">
                                    {move || format!("Affichage virtualisé : éléments {} à {} sur {}", window_start.get() + 1, (window_start.get() + 80).min(messages.with(|l| l.len())), messages.with(|l| l.len()))}
                                </span>
                                <div style="display:flex;gap:0.5rem;">
                                    <button
                                        type="button"
                                        class="btn btn-soft"
                                        disabled=move || window_start.get() == 0
                                        on:click=move |_| window_start.update(|s| *s = s.saturating_sub(60))
                                    >
                                        "Précédents"
                                    </button>
                                    <button
                                        type="button"
                                        class="btn btn-soft"
                                        disabled=move || window_start.get() + 80 >= messages.with(|l| l.len())
                                        on:click=move |_| window_start.update(|s| *s += 60)
                                    >
                                        "Suivants"
                                    </button>
                                </div>
                            </div>
                        </Show>

                        <div class={move || if grid_mode.get() { "messages-grid" } else { "messages-list" }}>
                            <For
                                each={move || visible_messages.get().into_iter().enumerate().collect::<Vec<_>>()}
                                key=|(_, m)| (m.id, m.is_favorite, m.listened, m.tags.len(), m.updated_at.timestamp())
                                children=move |(idx, msg)| {
                                    let msg_id = msg.id;
                                    let is_sel = Signal::derive(move || selected_ids.with(|s| s.contains(&msg_id)));
                                    let is_grid = grid_mode.get();
                                    view! {
                                        <MessageCard
                                            message=msg
                                            index=idx
                                            grid_mode=is_grid
                                            show_checkbox=true
                                            selected=is_sel
                                            on_toggle_select=toggle_select
                                            on_play=Callback::new(move |m| {
                                                let q = messages.get_untracked();
                                                player.play_message(m, q, toast);
                                            })
                                            on_open_detail=Callback::new(move |id| detail_id.set(Some(id)))
                                            on_toggle_fav=Callback::new(move |m: Message| {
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
                                                            player.apply_message_update(updated.clone());
                                                            messages.update(|list| {
                                                                if let Some(slot) = list.iter_mut().find(|x| x.id == updated.id) {
                                                                    *slot = updated;
                                                                }
                                                            });
                                                        }
                                                        Err(err) => toast.push_err(err.message),
                                                    }
                                                });
                                            })
                                            on_trash=Callback::new(move |id: Uuid| {
                                                spawn_local(async move {
                                                    match api::patch_message(
                                                        id,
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
                                                            toast.push_ok("Message déplacé à la corbeille.");
                                                            messages.update(|l| l.retain(|m| m.id != id));
                                                            selected_ids.update(|s| { s.remove(&id); });
                                                        }
                                                        Err(err) => toast.push_err(err.message),
                                                    }
                                                });
                                            })
                                            player=player
                                            toast=toast
                                        />
                                    }
                                }
                            />
                        </div>

                        <Show when=move || has_more.get()>
                            <div style="display:flex;justify-content:center;margin-top:1.5rem;">
                                <button
                                    type="button"
                                    class="btn btn-soft"
                                    disabled=move || loading_more.get()
                                    on:click=move |_| fetch_page(current_page.get_untracked() + 1, true)
                                >
                                    {move || if loading_more.get() { "Chargement..." } else { "Charger plus de vœux" }}
                                </button>
                            </div>
                        </Show>
                    </Show>
                </Show>
            </Show>

            <SelectionBar
                selected_count=selected_count
                on_download_zip=Callback::new(move |_| open_zip_modal(ZipScope::Selection))
                on_favorite_all=Callback::new(move |_| run_bulk(BulkActionKind::Favorite, None, "Ajoutés aux favoris"))
                on_add_tag=Callback::new(move |tag| run_bulk(BulkActionKind::AddTag, Some(tag), "Tag appliqué"))
                on_trash_all=Callback::new(move |_| run_bulk(BulkActionKind::Trash, None, "Déplacés à la corbeille"))
                on_clear=Callback::new(move |_| selected_ids.set(HashSet::new()))
            />

            <MessageDetailSheet
                message_id=detail_id
                player=player
                toast=toast
                on_updated=Callback::new(move |updated: Message| {
                    messages.update(|list| {
                        if let Some(slot) = list.iter_mut().find(|m| m.id == updated.id) {
                            *slot = updated;
                        }
                    });
                })
                on_trashed=Callback::new(move |id: Uuid| {
                    messages.update(|l| l.retain(|m| m.id != id));
                })
            />

            // Modale d'options de téléchargement ZIP (glass)
            <Show when=move || zip_modal_open.get()>
                <div
                    class="modal-backdrop"
                    role="dialog"
                    aria-modal="true"
                    aria-label="Téléchargement en lot (ZIP)"
                    on:click=move |_| zip_modal_open.set(false)
                >
                    <div class="modal-card glass-surface" on:click=move |ev| ev.stop_propagation()>
                        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:1rem;">
                            <h2>"Télécharger l'archive ZIP"</h2>
                            <button type="button" class="icon-btn" on:click=move |_| zip_modal_open.set(false) aria-label="Fermer">
                                <IconX />
                            </button>
                        </div>

                        <p style="color:var(--text-muted);margin-top:0;">
                            "L'archive générée en streaming inclut automatiquement le récapitulatif "
                            <code>"liste.csv"</code>
                            " avec les prénoms, durées, dates, tags et notes de montage."
                        </p>

                        <div style="display:flex;flex-direction:column;gap:0.75rem;margin:1rem 0;">
                            <label style="display:flex;align-items:center;gap:0.6rem;cursor:pointer;min-height:44px;">
                                <input
                                    type="checkbox"
                                    class="checkbox-touch"
                                    prop:checked=move || zip_audio_only.get()
                                    on:change=move |ev| zip_audio_only.set(event_target_checked(&ev))
                                />
                                <span>"Audio uniquement (exclure les fichiers vidéo)"</span>
                            </label>
                        </div>

                        <div style="display:flex;justify-content:flex-end;gap:0.75rem;margin-top:1.25rem;">
                            <button type="button" class="btn btn-outline" on:click=move |_| zip_modal_open.set(false)>
                                "Annuler"
                            </button>
                            <button
                                type="button"
                                class="btn btn-primary"
                                disabled=move || zip_busy.get()
                                on:click=start_zip_download
                            >
                                <IconDownload />
                                <span>{move || if zip_busy.get() { "Création du ZIP..." } else { "Lancer le téléchargement" }}</span>
                            </button>
                        </div>
                    </div>
                </div>
            </Show>
        </AdminShell>
    }
}
