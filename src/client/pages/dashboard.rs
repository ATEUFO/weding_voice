use chrono::Utc;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use uuid::Uuid;

use crate::client::api;
use crate::client::components::icons::{IconDownload, IconHeart, IconPlay};
use crate::client::components::message_card::MessageCard;
use crate::client::components::message_detail::MessageDetailSheet;
use crate::client::components::ornament::OrnamentDivider;
use crate::client::components::shell::AdminShell;
use crate::client::components::skeletons::DashboardSkeleton;
use crate::client::components::stat_card::StatCard;
use crate::client::state::player::PlayerState;
use crate::client::state::toast::ToastState;
use crate::shared::format::{format_date_fr, format_duration_hms};
use crate::shared::models::{
    DashboardStats, Message, MessagePatchRequest, MessageQuery, MessageStatus, WeddingConfig,
    ZipDownloadRequest, ZipScope,
};

#[component]
pub fn DashboardPage() -> impl IntoView {
    let player = expect_context::<PlayerState>();
    let toast = expect_context::<ToastState>();

    let loading = RwSignal::new(true);
    let stats = RwSignal::new(Option::<DashboardStats>::None);
    let config = RwSignal::new(Option::<WeddingConfig>::None);
    let detail_id = RwSignal::new(Option::<Uuid>::None);
    let zip_busy = RwSignal::new(false);

    let reload = move || {
        spawn_local(async move {
            let (s_res, c_res) = (api::get_stats().await, api::get_config().await);
            if let Ok(s) = s_res {
                stats.set(Some(s));
            }
            if let Ok(c) = c_res {
                config.set(Some(c));
            }
            loading.set(false);
        });
    };

    Effect::new(move |_| {
        reload();
    });

    // Synchronise les mises à jour de lecture / favori depuis le lecteur global
    Effect::new(move |_| {
        if let Some(updated) = player.last_updated_message.get() {
            stats.update(|opt| {
                if let Some(st) = opt {
                    if let Some(m) = st.recent_messages.iter_mut().find(|r| r.id == updated.id) {
                        *m = updated.clone();
                    }
                    st.unlistened_count = (st
                        .recent_messages
                        .iter()
                        .filter(|m| !m.listened)
                        .count() as i64)
                        .max(st.unlistened_count - if updated.listened { 1 } else { 0 });
                }
            });
        }
    });

    let listen_all = move |_| {
        spawn_local(async move {
            match api::list_messages(&MessageQuery {
                per_page: Some(100),
                ..Default::default()
            })
            .await
            {
                Ok(res) => {
                    if let Some(first) = res.items.first().cloned() {
                        player.continuous.set(true);
                        player.play_message(first, res.items, toast);
                    } else {
                        toast.push_ok("Aucun message à écouter pour le moment.");
                    }
                }
                Err(err) => toast.push_err(err.message),
            }
        });
    };

    let download_all_zip = move |_| {
        if zip_busy.get_untracked() {
            return;
        }
        zip_busy.set(true);
        toast.push_ok("Préparation de l'archive ZIP en cours...");
        spawn_local(async move {
            match api::download_zip_archive(ZipDownloadRequest {
                scope: ZipScope::All,
                ids: Vec::new(),
                audio_only: false,
            })
            .await
            {
                Ok(name) => toast.push_ok(format!("Archive téléchargée : {name}")),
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

    view! {
        <AdminShell>
            <div class="page-header">
                <div>
                    <h1>"Votre carnet de vœux"</h1>
                    <p class="page-subtitle">
                        {move || {
                            config
                                .get()
                                .map(|c| c.welcome_message)
                                .unwrap_or_else(|| "Tous les mots doux de vos proches réunis au même endroit.".to_string())
                        }}
                    </p>
                </div>

                <div class="quick-actions-row">
                    <Show when=move || !is_surprise_active()>
                        <button type="button" class="btn btn-primary" on:click=listen_all>
                            <IconPlay />
                            <span>"Tout écouter"</span>
                        </button>
                        <button type="button" class="btn btn-soft" disabled=move || zip_busy.get() on:click=download_all_zip>
                            <IconDownload />
                            <span>{move || if zip_busy.get() { "Création du ZIP..." } else { "Télécharger tout (ZIP)" }}</span>
                        </button>
                        <A href="/admin/messages?filter=favorites" attr:class="btn btn-outline">
                            <IconHeart filled=true />
                            <span>"Voir les favoris"</span>
                        </A>
                    </Show>
                </div>
            </div>

            <Show when=move || !loading.get() fallback=move || view! { <DashboardSkeleton /> }>
                {move || stats.get().map(|st| {
                    let pct = if st.guests_total > 0 {
                        ((st.guests_responded as f64 / st.guests_total as f64) * 100.0).round().clamp(0.0, 100.0)
                    } else {
                        0.0
                    };
                    let pct_style = format!("width: {pct:.0}%;");
                    let has_recent = !st.recent_messages.is_empty();
                    let recent_sv = StoredValue::new(st.recent_messages.clone());

                    view! {
                        <div>
                            <section class="stats-grid" aria-label="Statistiques des vœux">
                                <StatCard
                                    label="Vœux reçus"
                                    value=st.total_messages.to_string()
                                    hint=format!("{} audio · {} vidéo", st.audio_count, st.video_count)
                                    accent=true
                                />
                                <StatCard
                                    label="Ouvertures du lien"
                                    value=st.link_opens_count.to_string()
                                    hint="Visites uniques sur le lien invité".to_string()
                                />
                                <StatCard
                                    label="Durée totale"
                                    value=format_duration_hms(st.total_duration_seconds)
                                    hint="Temps cumulé pour le montage".to_string()
                                />
                                <StatCard
                                    label="Réponses invités"
                                    value=format!("{} / {}", st.guests_responded, st.guests_total)
                                    hint=format!("{pct:.0} % ont déjà enregistré")
                                />
                                <StatCard
                                    label="Non écoutés"
                                    value=st.unlistened_count.to_string()
                                    hint={if st.unlistened_count > 0 {
                                        "De beaux moments vous attendent".to_string()
                                    } else {
                                        "Tout a été écouté ✓".to_string()
                                    }}
                                />
                                <StatCard
                                    label="Coups de cœur"
                                    value=st.favorite_count.to_string()
                                    hint="Sélectionnés en favoris".to_string()
                                />
                            </section>

                            <section class="surface-card" style="margin-top:1.35rem;" aria-label="Progression des réponses">
                                <div style="display:flex;justify-content:space-between;align-items:baseline;gap:1rem;flex-wrap:wrap;">
                                    <h2 style="font-size:1.35rem;">"Participation des invités"</h2>
                                    <span style="color:var(--text-muted);font-size:0.95rem;">
                                        {format!("{} invités sur {} ont enregistré un message ({pct:.0} %)", st.guests_responded, st.guests_total)}
                                    </span>
                                </div>
                                <div class="progress-track" role="progressbar" aria-valuenow=pct.round().to_string() aria-valuemin="0" aria-valuemax="100">
                                    <div class="progress-fill" style=pct_style></div>
                                </div>
                            </section>

                            <OrnamentDivider />

                            <Show
                                when=move || !is_surprise_active()
                                fallback=move || {
                                    let until_label = config
                                        .get()
                                        .and_then(|c| c.surprise_until)
                                        .map(format_date_fr)
                                        .unwrap_or_default();
                                    view! {
                                        <section class="empty-state" aria-label="Mode surprise actif">
                                            <h2 style="margin-bottom:0.5rem;">"Mode surprise activé"</h2>
                                            <p style="max-width:520px;margin:0 auto;">
                                                "Pour garder l'émotion intacte, l'écoute et les prénoms sont délicatement voilés jusqu'au "
                                                <strong>{until_label}</strong>
                                                ". Seuls les compteurs ci-dessus vous montrent l'élan de vos proches."
                                            </p>
                                        </section>
                                    }
                                }
                            >
                                <section aria-label="Derniers messages reçus">
                                    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:1rem;">
                                        <h2>"Derniers messages reçus"</h2>
                                        <A href="/admin/messages" attr:class="btn btn-outline">
                                            "Voir tous les vœux"
                                        </A>
                                    </div>

                                    <Show
                                        when=move || has_recent
                                        fallback=move || view! {
                                            <div class="empty-state">
                                                "Aucun message pour l'instant, vos proches y travaillent 💌"
                                            </div>
                                        }
                                    >
                                        <div class="messages-list">
                                            {recent_sv.get_value().into_iter().enumerate().map(|(idx, msg)| {
                                                let q_clone = recent_sv.get_value();
                                                let selected = Signal::derive(|| false);
                                                view! {
                                                    <MessageCard
                                                        message=msg
                                                        index=idx
                                                        grid_mode=false
                                                        show_checkbox=false
                                                        selected=selected
                                                        on_toggle_select=Callback::new(|_| {})
                                                        on_play=Callback::new(move |m| {
                                                            player.play_message(m, q_clone.clone(), toast);
                                                        })
                                                        on_open_detail=Callback::new(move |id| detail_id.set(Some(id)))
                                                        on_toggle_fav=Callback::new(move |m: Message| {
                                                            let next = !m.is_favorite;
                                                            spawn_local(async move {
                                                                if let Ok(updated) = api::patch_message(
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
                                                                    player.apply_message_update(updated);
                                                                    reload();
                                                                }
                                                            });
                                                        })
                                                        on_trash=Callback::new(move |id: Uuid| {
                                                            spawn_local(async move {
                                                                if api::patch_message(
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
                                                                .is_ok()
                                                                {
                                                                    toast.push_ok("Message envoyé à la corbeille.");
                                                                    reload();
                                                                }
                                                            });
                                                        })
                                                        player=player
                                                        toast=toast
                                                    />
                                                }
                                            }).collect_view()}
                                        </div>
                                    </Show>
                                </section>
                            </Show>
                        </div>
                    }
                })}
            </Show>

            <MessageDetailSheet
                message_id=detail_id
                player=player
                toast=toast
                on_updated=Callback::new(move |_| reload())
                on_trashed=Callback::new(move |_| reload())
            />
        </AdminShell>
    }
}
