pub mod api;
pub mod state;
pub mod steps_intro;
pub mod steps_record;

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_params_map;

use crate::client::components::shell::ToastStack;
use crate::client::guest::api::{
    call_js_async, get_bool_prop, get_f64_prop, get_peaks_prop, get_str_prop,
    load_recorder_module,
};
use crate::client::guest::state::{local_storage_get, local_storage_set, GuestContext, GuestStep};
use crate::client::guest::steps_intro::{
    CollectionClosedStep, FormatStep, InAppGateStep, NameStep, ReturningGuestStep, WelcomeStep,
};
use crate::client::guest::steps_record::{
    PermissionStep, RecordStep, ReviewStep, ThankYouStep, UploadStep,
};
use crate::client::state::theme::ThemeState;
use crate::client::state::toast::ToastState;
use crate::shared::models::{CollectionState, MediaType};

fn detect_webview_fast() -> (Option<String>, bool, bool, Option<String>, String) {
    let ua = web_sys::window()
        .and_then(|w| w.navigator().user_agent().ok())
        .unwrap_or_default();
    let lower = ua.to_ascii_lowercase();
    let is_ios = lower.contains("iphone") || lower.contains("ipad") || lower.contains("ipod");
    let is_android = lower.contains("android");

    let in_app = if lower.contains("whatsapp") {
        Some("WhatsApp".to_string())
    } else if lower.contains("instagram") {
        Some("Instagram".to_string())
    } else if lower.contains("fban") || lower.contains("fbav") || lower.contains("fb_iab") {
        Some("Facebook".to_string())
    } else if lower.contains("messenger") {
        Some("Messenger".to_string())
    } else if lower.contains("tiktok") || lower.contains("bytedancewebview") {
        Some("TikTok".to_string())
    } else if lower.contains("linkedinapp") {
        Some("LinkedIn".to_string())
    } else {
        None
    };

    let intent_url = if is_android {
        web_sys::window().and_then(|w| w.location().href().ok()).map(|href| {
            let clean = href
                .trim_start_matches("https://")
                .trim_start_matches("http://");
            let scheme = if href.starts_with("https://") {
                "https"
            } else {
                "http"
            };
            format!("intent://{clean}#Intent;scheme={scheme};package=com.android.chrome;end")
        })
    } else {
        None
    };

    let guide = if is_ios {
        "Dans Safari : touchez « aA » ou le cadenas à côté de l'adresse, puis Réglages du site web → Autoriser le micro et la caméra.".to_string()
    } else if is_android {
        "Dans Chrome : touchez le cadenas à gauche de la barre d'adresse → Autorisations → Activez Micro et Caméra.".to_string()
    } else {
        "Cliquez sur le cadenas à gauche de la barre d'adresse pour autoriser le microphone (et la caméra).".to_string()
    };

    (in_app, is_ios, is_android, intent_url, guide)
}

fn ensure_guest_session_id() -> String {
    if let Some(existing) = local_storage_get("wedding_guest_session_id")
        && existing.len() >= 8
    {
        return existing;
    }
    let rand_a = (js_sys::Math::random() * 1e16) as u64;
    let rand_b = (js_sys::Math::random() * 1e16) as u64;
    let id = format!("sess-{rand_a:x}-{rand_b:x}");
    local_storage_set("wedding_guest_session_id", &id);
    id
}

#[component]
pub fn GuestPortalPage() -> impl IntoView {
    let theme = expect_context::<ThemeState>();
    let toast = expect_context::<ToastState>();
    let params = use_params_map();
    let slug_param = params.with_untracked(|m| m.get("slug"));

    let ctx = GuestContext::new(slug_param.clone());
    let loading = RwSignal::new(true);
    let load_error = RwSignal::new(Option::<String>::None);

    let (in_app, is_ios, is_android, intent_url, guide) = detect_webview_fast();
    let has_in_app = in_app.is_some();
    ctx.in_app_browser.set(in_app);
    ctx.is_ios.set(is_ios);
    ctx.is_android.set(is_android);
    ctx.android_intent_url.set(intent_url);
    ctx.browser_guide.set(guide);

    let fetch_initial = move || {
        loading.set(true);
        load_error.set(None);
        let slug_arg = ctx.guest_slug.get_untracked();

        spawn_local(async move {
            match api::get_public_config(slug_arg.as_deref()).await {
                Ok(cfg) => {
                    // Applique la palette configurée par Amir & Leslie
                    theme.set_palette(&cfg.theme_overrides.palette);
                    if cfg.theme_overrides.mode == "light" || cfg.theme_overrides.mode == "dark" {
                        theme.set_mode(&cfg.theme_overrides.mode);
                    }
                    if ctx.guest_name.get_untracked().trim().is_empty()
                        && let Some(ref hint) = cfg.guest_name_hint
                    {
                        ctx.guest_name.set(hint.clone());
                    }

                    let col_state = cfg.collection_state;
                    ctx.config.set(Some(cfg));

                    // Enregistre l'ouverture du lien (1 fois par session)
                    let sess_id = ensure_guest_session_id();
                    let _ = api::record_link_open(&sess_id, slug_arg.as_deref()).await;

                    if col_state != CollectionState::Open {
                        ctx.step.set(GuestStep::Closed);
                    } else if has_in_app {
                        ctx.step.set(GuestStep::InAppGate);
                    } else if let Some(tok) = ctx.edit_token.get_untracked()
                        && let Ok(mine) = api::get_my_messages(&tok).await
                        && !mine.items.is_empty()
                    {
                        ctx.my_messages.set(mine.items);
                        ctx.step.set(GuestStep::Returning);
                    }
                }
                Err(err) => {
                    load_error.set(Some(err.message));
                }
            }
            loading.set(false);

            // Vérifie discrètement s'il existe un enregistrement en attente dans IndexedDB
            if let Ok(mod_val) = load_recorder_module().await {
                ctx.recorder_mod.set(Some(mod_val.clone()));
                if let Ok(draft_js) = call_js_async(&mod_val, "loadPendingDraftFromDb", &[]).await
                    && !draft_js.is_null()
                    && !draft_js.is_undefined()
                {
                    ctx.pending_draft_available.set(true);
                }
            }
        });
    };

    Effect::new(move |_| {
        fetch_initial();
    });

    let resume_pending_draft = move |_| {
        let Some(mod_val) = ctx.recorder_mod.get_untracked() else {
            return;
        };
        spawn_local(async move {
            if let Ok(draft) = call_js_async(&mod_val, "loadPendingDraftFromDb", &[]).await
                && !draft.is_null()
            {
                if let Some(n) = api::get_str_prop(&draft, "guestName") {
                    ctx.guest_name.set(n);
                }
                ctx.relation.set(api::get_str_prop(&draft, "relation"));
                ctx.theme_prompt.set(api::get_str_prop(&draft, "themePrompt"));
                let mt = if api::get_str_prop(&draft, "mediaType").as_deref() == Some("video") {
                    MediaType::Video
                } else {
                    MediaType::Audio
                };
                ctx.media_type.set(mt);
                ctx.recorded_mime.set(
                    api::get_str_prop(&draft, "mimeType").unwrap_or_else(|| "audio/webm".to_string()),
                );
                ctx.recorded_size
                    .set(get_f64_prop(&draft, "sizeBytes").unwrap_or(0.0) as i64);
                ctx.recorded_duration
                    .set(get_f64_prop(&draft, "durationSeconds").unwrap_or(10.0) as i32);
                ctx.preview_url.set(api::get_str_prop(&draft, "objectUrl"));
                ctx.recorded_peaks.set(get_peaks_prop(&draft, "peaks"));
                ctx.step.set(GuestStep::Upload);
            }
        });
    };

    let on_pick_file_global = Callback::new(move |file: web_sys::File| {
        let cfg = ctx.config.get_untracked();
        let max_a = cfg.as_ref().map(|c| c.max_audio_size_bytes as f64).unwrap_or(15_728_640.0);
        let max_v = cfg.as_ref().map(|c| c.max_video_size_bytes as f64).unwrap_or(157_286_400.0);
        spawn_local(async move {
            let mod_val = match ctx.recorder_mod.get_untracked() {
                Some(m) => m,
                None => match load_recorder_module().await {
                    Ok(m) => {
                        ctx.recorder_mod.set(Some(m.clone()));
                        m
                    }
                    Err(e) => {
                        toast.push_err(e);
                        return;
                    }
                },
            };
            match call_js_async(
                &mod_val,
                "validateImportedFile",
                &[file.into(), max_a.into(), max_v.into()],
            )
            .await
            {
                Ok(res) => {
                    if !get_bool_prop(&res, "ok") {
                        toast.push_err(
                            get_str_prop(&res, "error").unwrap_or_else(|| "Fichier refusé.".to_string()),
                        );
                        return;
                    }
                    let mt = if get_str_prop(&res, "mediaType").as_deref() == Some("video") {
                        MediaType::Video
                    } else {
                        MediaType::Audio
                    };
                    ctx.media_type.set(mt);
                    ctx.recorded_mime.set(
                        get_str_prop(&res, "mimeType").unwrap_or_else(|| "audio/mp4".to_string()),
                    );
                    ctx.recorded_size
                        .set(get_f64_prop(&res, "sizeBytes").unwrap_or(0.0) as i64);
                    ctx.recorded_duration
                        .set(get_f64_prop(&res, "durationSeconds").unwrap_or(15.0) as i32);
                    ctx.preview_url.set(get_str_prop(&res, "objectUrl"));
                    ctx.recorded_peaks.set(get_peaks_prop(&res, "peaks"));
                    if ctx.guest_name.get_untracked().trim().len() < 2 {
                        ctx.guest_name.set("Invité(e)".to_string());
                    }
                    ctx.step.set(GuestStep::Review);
                }
                Err(e) => toast.push_err(e),
            }
        });
    });

    view! {
        <div class="guest-shell">
            <main class="guest-container">
                <header class="guest-topbar">
                    <Show when=move || ctx.step.get().can_go_back()>
                        <button
                            type="button"
                            class="guest-back-btn"
                            on:click=move |_| ctx.go_back()
                            aria-label="Revenir à l'étape précédente"
                        >
                            "← Retour"
                        </button>
                    </Show>

                    {move || ctx.step.get().progress_dot().map(|active_idx| view! {
                        <div class="guest-dots" aria-label=format!("Étape {} sur 4", active_idx + 1)>
                            {(0..4).map(|idx| {
                                let cls = if idx == active_idx {
                                    "guest-dot is-active"
                                } else if idx < active_idx {
                                    "guest-dot is-done"
                                } else {
                                    "guest-dot"
                                };
                                view! { <span class=cls></span> }
                            }).collect_view()}
                        </div>
                    })}
                </header>

                // Bandeau reprise IndexedDB si un envoi précédent a été interrompu
                <Show when=move || ctx.pending_draft_available.get() && ctx.step.get() != GuestStep::Upload>
                    <div class="surface-card" style="padding:0.9rem 1rem;border-color:var(--accent);display:flex;align-items:center;justify-content:space-between;gap:0.75rem;flex-wrap:wrap;">
                        <span style="font-size:0.92rem;">
                            "Un enregistrement précédent n'avait pas fini d'être envoyé."
                        </span>
                        <div style="display:flex;gap:0.5rem;">
                            <button type="button" class="btn btn-primary" style="min-height:44px;" on:click=resume_pending_draft>
                                "Terminer l'envoi"
                            </button>
                            <button
                                type="button"
                                class="btn btn-ghost"
                                style="min-height:44px;"
                                on:click=move |_| {
                                    ctx.pending_draft_available.set(false);
                                    if let Some(m) = ctx.recorder_mod.get_untracked() {
                                        spawn_local(async move {
                                            let _ = call_js_async(&m, "clearPendingDraftFromDb", &[]).await;
                                        });
                                    }
                                }
                            >
                                "Ignorer"
                            </button>
                        </div>
                    </div>
                </Show>

                <Show
                    when=move || !loading.get()
                    fallback=move || view! {
                        <div class="guest-stage">
                            <div class="surface-card" style="padding:2rem 1.5rem;">
                                <div class="skeleton-block" style="height:46px;width:68%;margin:0 auto 1rem;"></div>
                                <div class="skeleton-block" style="height:22px;width:90%;margin:0 auto 0.6rem;"></div>
                                <div class="skeleton-block" style="height:54px;width:100%;margin-top:1.5rem;"></div>
                            </div>
                        </div>
                    }
                >
                    <Show
                        when=move || load_error.get().is_none()
                        fallback=move || view! {
                            <div class="guest-stage">
                                <div class="surface-card" style="padding:2rem 1.4rem;text-align:center;">
                                    <h1 class="guest-h1" style="margin-bottom:0.5rem;">"Connexion momentanément impossible"</h1>
                                    <p class="guest-reassure">{move || load_error.get().unwrap_or_default()}</p>
                                    <button type="button" class="btn btn-primary guest-btn-xl" style="margin-top:1rem;" on:click=move |_| fetch_initial()>
                                        "Réessayer"
                                    </button>
                                </div>
                            </div>
                        }
                    >
                        {move || match ctx.step.get() {
                            GuestStep::InAppGate => view! { <InAppGateStep ctx=ctx toast=toast on_pick_file=on_pick_file_global /> }.into_any(),
                            GuestStep::Closed => view! { <CollectionClosedStep ctx=ctx /> }.into_any(),
                            GuestStep::Returning => view! { <ReturningGuestStep ctx=ctx toast=toast /> }.into_any(),
                            GuestStep::Welcome => view! { <WelcomeStep ctx=ctx /> }.into_any(),
                            GuestStep::Name => view! { <NameStep ctx=ctx /> }.into_any(),
                            GuestStep::Format => view! { <FormatStep ctx=ctx toast=toast /> }.into_any(),
                            GuestStep::Permission => view! { <PermissionStep ctx=ctx toast=toast on_pick_file=on_pick_file_global /> }.into_any(),
                            GuestStep::Record => view! { <RecordStep ctx=ctx toast=toast /> }.into_any(),
                            GuestStep::Review => view! { <ReviewStep ctx=ctx toast=toast /> }.into_any(),
                            GuestStep::Upload => view! { <UploadStep ctx=ctx /> }.into_any(),
                            GuestStep::ThankYou => view! { <ThankYouStep ctx=ctx toast=toast /> }.into_any(),
                        }}
                    </Show>
                </Show>

                <div style="height:4px;"></div>
            </main>
            <ToastStack toast=toast />
        </div>
    }
}
