use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Serialize;
use wasm_bindgen::JsCast;
use web_sys::HtmlMediaElement;

use crate::client::components::icons::{
    IconCopy, IconMic, IconPause, IconPlay, IconRotateCcw, IconVideo, IconX,
};
use crate::client::guest::api::{
    call_js_async, call_js_sync, get_bool_prop, get_f64_prop, get_peaks_prop, get_str_prop,
    load_recorder_module, make_cb_bool, make_cb_f64, make_cb_js, make_cb_unit, to_js_value,
};
use crate::client::guest::state::{GuestContext, GuestStep};
use crate::client::state::toast::ToastState;
use crate::shared::format::format_duration_short;
use crate::shared::models::MediaType;

#[component]
pub fn PermissionStep(
    ctx: GuestContext,
    toast: ToastState,
    on_pick_file: Callback<web_sys::File>,
) -> impl IntoView {
    let checking = RwSignal::new(false);
    let is_video = move || ctx.media_type.get() == MediaType::Video;

    let ask_permission = move |_| {
        if checking.get_untracked() {
            return;
        }
        checking.set(true);
        ctx.permission_error.set(None);
        let mt = if ctx.media_type.get_untracked() == MediaType::Video {
            "video"
        } else {
            "audio"
        };

        spawn_local(async move {
            let mod_val = match ctx.recorder_mod.get_untracked() {
                Some(m) => m,
                None => match load_recorder_module().await {
                    Ok(m) => {
                        ctx.recorder_mod.set(Some(m.clone()));
                        m
                    }
                    Err(e) => {
                        checking.set(false);
                        toast.push_err(e);
                        return;
                    }
                },
            };

            match call_js_async(
                &mod_val,
                "requestMediaPermission",
                &[
                    wasm_bindgen::JsValue::from_str(mt),
                    wasm_bindgen::JsValue::from_str("user"),
                ],
            )
            .await
            {
                Ok(res) => {
                    if get_bool_prop(&res, "ok") {
                        ctx.step.set(GuestStep::Record);
                    } else {
                        let reason = get_str_prop(&res, "reason")
                            .unwrap_or_else(|| "denied".to_string());
                        ctx.permission_error.set(Some(reason));
                    }
                }
                Err(_) => ctx.permission_error.set(Some("denied".to_string())),
            }
            checking.set(false);
        });
    };

    view! {
        <section class="guest-stage">
            <div class="surface-card" style="padding:1.75rem 1.4rem;text-align:center;display:flex;flex-direction:column;gap:1rem;">
                <div style="display:flex;justify-content:center;">
                    <span class="format-card-icon" style="width:60px;height:60px;">
                        {move || if is_video() { view! { <IconVideo /> }.into_any() } else { view! { <IconMic /> }.into_any() }}
                    </span>
                </div>

                <h1 class="guest-h1">
                    {move || if is_video() {
                        "Accès au micro et à la caméra"
                    } else {
                        "Accès au microphone"
                    }}
                </h1>

                <p class="guest-reassure">
                    "Pour enregistrer, votre navigateur va demander l'accès à votre micro"
                    {move || if is_video() { " et à votre caméra" } else { "" }}
                    ". Rien n'est enregistré tant que vous n'appuyez pas sur le bouton."
                </p>

                <Show when=move || ctx.permission_error.get().is_some()>
                    <div class="pin-error-box" role="alert" style="text-align:left;">
                        {move || match ctx.permission_error.get().as_deref() {
                            Some("not_found") => view! {
                                <div>
                                    <strong>"Aucun microphone détecté sur cet appareil."</strong>
                                    <p style="margin:0.35rem 0 0;">"Vous pouvez tout de même enregistrer un message avec l'application caméra/dictaphone du téléphone et l'importer ci-dessous."</p>
                                </div>
                            }.into_any(),
                            Some("unsupported") => view! {
                                <div>
                                    <strong>"Enregistrement direct non disponible sur ce navigateur."</strong>
                                    <p style="margin:0.35rem 0 0;">"Utilisez le bouton ci-dessous pour enregistrer ou importer un fichier depuis votre téléphone."</p>
                                </div>
                            }.into_any(),
                            _ => view! {
                                <div>
                                    <strong>"L'autorisation a été refusée."</strong>
                                    <p style="margin:0.35rem 0 0;">{ctx.browser_guide.get()}</p>
                                </div>
                            }.into_any(),
                        }}
                    </div>
                </Show>

                <div class="guest-thumb-cta">
                    <button
                        type="button"
                        class="btn btn-primary guest-btn-xl"
                        disabled=move || checking.get()
                        on:click=ask_permission
                    >
                        {move || if checking.get() {
                            "Préparation..."
                        } else if ctx.permission_error.get().is_some() {
                            "Réessayer"
                        } else {
                            "Autoriser et continuer"
                        }}
                    </button>

                    <label class="btn btn-outline guest-btn-xl" style="cursor:pointer;">
                        <span>"Importer un enregistrement"</span>
                        <input
                            type="file"
                            accept="audio/*,video/*"
                            capture="user"
                            style="display:none;"
                            on:change=move |ev| {
                                if let Some(target) = ev.target()
                                    && let Ok(input) = target.dyn_into::<web_sys::HtmlInputElement>()
                                    && let Some(files) = input.files()
                                    && let Some(file) = files.get(0)
                                {
                                    on_pick_file.run(file);
                                }
                            }
                        />
                    </label>
                </div>
            </div>
        </section>
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordPhase {
    Ready,
    Countdown,
    Recording,
    Paused,
    Interrupted,
}

#[component]
pub fn RecordStep(ctx: GuestContext, toast: ToastState) -> impl IntoView {
    let phase = RwSignal::new(RecordPhase::Ready);
    let countdown_val = RwSignal::new(3i32);
    let countdown_nonce = RwSignal::new(0u64);
    let elapsed_secs = RwSignal::new(0i32);
    let level_val = RwSignal::new(0.15f64);
    let quiet_warning = RwSignal::new(false);
    let can_pause = RwSignal::new(false);
    let facing_mode = RwSignal::new("user".to_string());
    let theme_expanded = RwSignal::new(true);
    let auto_stopped_notice = RwSignal::new(false);

    let max_secs = move || ctx.config.get().map(|c| c.max_duration_seconds).unwrap_or(120);
    let is_video = move || ctx.media_type.get() == MediaType::Video;

    // Attache le flux vidéo à l'élément <video> en miroir si vidéo
    Effect::new(move |_| {
        if is_video()
            && let Some(mod_val) = ctx.recorder_mod.get()
        {
            spawn_local(async move {
                TimeoutFuture::new(40).await;
                let _ = call_js_sync(
                    &mod_val,
                    "attachVideoPreview",
                    &[wasm_bindgen::JsValue::from_str("guest-video-preview")],
                );
            });
        }
    });

    // Libère la caméra/micro uniquement si l'invité quitte sans passer par finish
    on_cleanup(move || {
        if ctx.step.get_untracked() != GuestStep::Review
            && let Some(mod_val) = ctx.recorder_mod.get_untracked()
        {
            let _ = call_js_sync(&mod_val, "stopPreviewStream", &[]);
        }
    });

    let begin_actual_recording = move || {
        let Some(mod_val) = ctx.recorder_mod.get_untracked() else {
            toast.push_err("Module d'enregistrement introuvable.");
            phase.set(RecordPhase::Ready);
            return;
        };
        let max_s = max_secs();
        elapsed_secs.set(0);
        quiet_warning.set(false);
        auto_stopped_notice.set(false);

        let on_tick = make_cb_f64(move |sec| {
            elapsed_secs.set(sec as i32);
        });
        let on_level = make_cb_f64(move |lvl| {
            level_val.set(lvl);
        });
        let on_quiet = make_cb_bool(move |is_quiet| {
            quiet_warning.set(is_quiet);
        });
        let on_interrupted = make_cb_unit(move || {
            phase.set(RecordPhase::Interrupted);
        });
        let on_auto_stopped = make_cb_unit(move || {
            auto_stopped_notice.set(true);
        });
        let on_finish = make_cb_js(move |res| {
            ctx.preview_url.set(get_str_prop(&res, "objectUrl"));
            ctx.recorded_mime.set(
                get_str_prop(&res, "mimeType").unwrap_or_else(|| "audio/webm".to_string()),
            );
            ctx.recorded_size
                .set(get_f64_prop(&res, "sizeBytes").unwrap_or(0.0) as i64);
            ctx.recorded_duration
                .set(get_f64_prop(&res, "durationSeconds").unwrap_or(1.0) as i32);
            ctx.recorded_peaks.set(get_peaks_prop(&res, "peaks"));
            if let Some(m) = ctx.recorder_mod.get_untracked() {
                let _ = call_js_sync(&m, "stopPreviewStream", &[]);
            }
            ctx.step.set(GuestStep::Review);
        });

        let cbs = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&cbs, &"onTick".into(), on_tick.as_ref());
        let _ = js_sys::Reflect::set(&cbs, &"onLevel".into(), on_level.as_ref());
        let _ = js_sys::Reflect::set(&cbs, &"onQuietWarning".into(), on_quiet.as_ref());
        let _ = js_sys::Reflect::set(&cbs, &"onInterrupted".into(), on_interrupted.as_ref());
        let _ = js_sys::Reflect::set(&cbs, &"onAutoStopped".into(), on_auto_stopped.as_ref());
        let _ = js_sys::Reflect::set(&cbs, &"onFinish".into(), on_finish.as_ref());

        // Garde les closures vivantes pour la durée de la session d'enregistrement
        on_tick.forget();
        on_level.forget();
        on_quiet.forget();
        on_interrupted.forget();
        on_auto_stopped.forget();
        on_finish.forget();

        spawn_local(async move {
            match call_js_async(
                &mod_val,
                "startRecording",
                &[wasm_bindgen::JsValue::from_f64(max_s as f64), cbs.into()],
            )
            .await
            {
                Ok(res) => {
                    if get_bool_prop(&res, "ok") {
                        can_pause.set(get_bool_prop(&res, "canPause"));
                        phase.set(RecordPhase::Recording);
                    } else {
                        phase.set(RecordPhase::Ready);
                        toast.push_err("Impossible de démarrer l'enregistrement.");
                    }
                }
                Err(e) => {
                    phase.set(RecordPhase::Ready);
                    toast.push_err(e);
                }
            }
        });
    };

    let start_countdown = move |_| {
        if phase.get_untracked() != RecordPhase::Ready {
            return;
        }
        let nonce = countdown_nonce.get_untracked() + 1;
        countdown_nonce.set(nonce);
        countdown_val.set(3);
        phase.set(RecordPhase::Countdown);

        spawn_local(async move {
            for step_num in [3, 2, 1] {
                if countdown_nonce.get_untracked() != nonce
                    || phase.get_untracked() != RecordPhase::Countdown
                {
                    return;
                }
                countdown_val.set(step_num);
                TimeoutFuture::new(850).await;
            }
            if countdown_nonce.get_untracked() == nonce
                && phase.get_untracked() == RecordPhase::Countdown
            {
                begin_actual_recording();
            }
        });
    };

    let cancel_countdown = move |_| {
        countdown_nonce.update(|n| *n += 1);
        phase.set(RecordPhase::Ready);
    };

    let stop_now = move |_| {
        if let Some(mod_val) = ctx.recorder_mod.get_untracked() {
            let _ = call_js_sync(&mod_val, "stopRecording", &[false.into()]);
        }
    };

    let toggle_pause = move |_| {
        let Some(mod_val) = ctx.recorder_mod.get_untracked() else {
            return;
        };
        if phase.get_untracked() == RecordPhase::Recording {
            if call_js_sync(&mod_val, "pauseRecording", &[])
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                phase.set(RecordPhase::Paused);
            }
        } else if matches!(
            phase.get_untracked(),
            RecordPhase::Paused | RecordPhase::Interrupted
        ) && call_js_sync(&mod_val, "resumeRecording", &[])
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            phase.set(RecordPhase::Recording);
        }
    };

    let flip_camera = move |_| {
        let Some(mod_val) = ctx.recorder_mod.get_untracked() else {
            return;
        };
        spawn_local(async move {
            if let Ok(res) = call_js_async(
                &mod_val,
                "switchCamera",
                &[wasm_bindgen::JsValue::from_str("guest-video-preview")],
            )
            .await
                && let Some(fm) = get_str_prop(&res, "facingMode")
            {
                facing_mode.set(fm);
            }
        });
    };

    let progress_pct = move || {
        let m = max_secs().max(1) as f64;
        ((elapsed_secs.get() as f64 / m) * 100.0).clamp(0.0, 100.0)
    };
    let near_end = move || {
        let rem = max_secs() - elapsed_secs.get();
        phase.get() == RecordPhase::Recording && rem > 0 && rem <= 10
    };

    view! {
        <section class="guest-stage">
            // Rappel du thème choisi (repliable)
            {move || ctx.theme_prompt.get().map(|prompt| view! {
                <button
                    type="button"
                    class="theme-reminder-pill"
                    style="cursor:pointer;display:flex;justify-content:space-between;align-items:center;"
                    on:click=move |_| theme_expanded.update(|b| *b = !*b)
                >
                    <span>
                        <strong>"Idée choisie : "</strong>
                        <Show when=move || theme_expanded.get() fallback=move || view! { <span>"(appuyez pour afficher)"</span> }>
                            <span>{prompt.clone()}</span>
                        </Show>
                    </span>
                </button>
            })}

            // Écran d'enregistrement STRICTEMENT OPAQUE (zéro glassmorphism)
            <div class="record-stage">
                <Show when=is_video>
                    <div class="video-preview-frame">
                        <video
                            id="guest-video-preview"
                            muted
                            playsinline
                            class={move || if facing_mode.get() == "user" { "video-preview-el is-mirrored" } else { "video-preview-el" }}
                        ></video>
                        <div class="video-guide-box" aria-hidden="true"></div>
                        <Show when=move || phase.get() == RecordPhase::Ready>
                            <button
                                type="button"
                                class="btn btn-soft"
                                style="position:absolute;right:10px;bottom:10px;min-height:44px;padding:0.4rem 0.8rem;"
                                on:click=flip_camera
                            >
                                "Changer de caméra"
                            </button>
                        </Show>
                    </div>
                </Show>

                <Show when=move || phase.get() == RecordPhase::Countdown>
                    <div style="display:flex;flex-direction:column;align-items:center;gap:0.85rem;padding:1rem 0;">
                        <div class="record-countdown-badge" aria-live="assertive">
                            {move || countdown_val.get()}
                        </div>
                        <p style="margin:0;color:var(--text-muted);">"Préparez-vous..."</p>
                        <button type="button" class="btn btn-outline" on:click=cancel_countdown>
                            "Annuler"
                        </button>
                    </div>
                </Show>

                <Show when=move || phase.get() != RecordPhase::Countdown>
                    <div class="record-timer" aria-live="polite">
                        {move || format!("{} / {}", format_duration_short(elapsed_secs.get() as f64), format_duration_short(max_secs() as f64))}
                    </div>

                    <div class="progress-track" style="margin:0;width:100%;">
                        <div class="progress-fill" style={move || format!("width:{:.1}%;", progress_pct())}></div>
                    </div>

                    // VU-mètre AnalyserNode
                    <div class="record-vu-meter" aria-hidden="true">
                        {(0..9).map(|idx| {
                            view! {
                                <span
                                    class="record-vu-bar"
                                    style={move || {
                                        let active = matches!(phase.get(), RecordPhase::Recording);
                                        let base = if active {
                                            let shape = 1.0 - ((idx as f64 - 4.0).abs() * 0.14);
                                            (8.0 + level_val.get() * 28.0 * shape).clamp(6.0, 34.0)
                                        } else {
                                            6.0
                                        };
                                        format!("height:{base:.0}px;")
                                    }}
                                ></span>
                            }
                        }).collect_view()}
                    </div>

                    <Show when=move || quiet_warning.get() && phase.get() == RecordPhase::Recording>
                        <p role="status" style="margin:0;color:var(--primary-ink);font-size:0.95rem;font-weight:500;">
                            "On vous entend à peine, rapprochez-vous un peu du micro"
                        </p>
                    </Show>

                    <Show when=near_end>
                        <p role="status" style="margin:0;color:var(--primary-ink);font-size:0.95rem;font-weight:600;">
                            {move || format!("Plus que {} secondes...", (max_secs() - elapsed_secs.get()).max(0))}
                        </p>
                    </Show>

                    <Show when=move || phase.get() == RecordPhase::Interrupted>
                        <div class="surface-card" style="background:var(--surface-soft);padding:0.9rem;width:100%;">
                            <p style="margin:0 0 0.65rem;font-weight:600;">
                                "L'enregistrement a été mis en pause suite au changement d'écran. Ce qui est enregistré est conservé."
                            </p>
                            <div style="display:flex;gap:0.5rem;justify-content:center;flex-wrap:wrap;">
                                <button type="button" class="btn btn-primary" on:click=toggle_pause>"Reprendre"</button>
                                <button type="button" class="btn btn-outline" on:click=stop_now>"Terminer ici"</button>
                            </div>
                        </div>
                    </Show>

                    <div class="record-btn-wrap">
                        <Show
                            when=move || phase.get() == RecordPhase::Ready
                            fallback=move || view! {
                                <div style="display:flex;align-items:center;gap:1rem;">
                                    <Show when=move || can_pause.get() && matches!(phase.get(), RecordPhase::Recording | RecordPhase::Paused)>
                                        <button
                                            type="button"
                                            class="icon-btn"
                                            style="width:52px;height:52px;"
                                            on:click=toggle_pause
                                            aria-label=move || if phase.get() == RecordPhase::Paused { "Reprendre l'enregistrement" } else { "Mettre en pause" }
                                        >
                                            {move || if phase.get() == RecordPhase::Paused { view! { <IconPlay /> }.into_any() } else { view! { <IconPause /> }.into_any() }}
                                        </button>
                                    </Show>

                                    <button
                                        type="button"
                                        class="record-main-btn is-recording"
                                        on:click=stop_now
                                        aria-label="Terminer l'enregistrement"
                                    >
                                        <span style="width:24px;height:24px;border-radius:6px;background:#FFFFFF;display:block;"></span>
                                    </button>
                                </div>
                            }
                        >
                            <button
                                type="button"
                                class="record-main-btn"
                                on:click=start_countdown
                                aria-label="Démarrer l'enregistrement"
                            >
                                <span style="width:28px;height:28px;border-radius:50%;background:#FFFFFF;display:block;"></span>
                            </button>
                        </Show>
                    </div>

                    <p style="margin:0;color:var(--text-muted);font-size:0.95rem;">
                        {move || match phase.get() {
                            RecordPhase::Ready => "Appuyez sur le grand bouton pour commencer",
                            RecordPhase::Recording => "Appuyez sur le carré pour terminer",
                            RecordPhase::Paused => "En pause — appuyez sur lecture pour reprendre ou sur le carré pour terminer",
                            RecordPhase::Interrupted => "Enregistrement sécurisé",
                            RecordPhase::Countdown => "",
                        }}
                    </p>
                </Show>
            </div>
        </section>
    }
}

#[component]
pub fn ReviewStep(ctx: GuestContext, toast: ToastState) -> impl IntoView {
    let consent = RwSignal::new(true);
    let restart_confirm_open = RwSignal::new(false);
    let ws_mounted = RwSignal::new(false);

    let is_video = move || ctx.media_type.get() == MediaType::Video;
    let url = move || ctx.preview_url.get().unwrap_or_default();

    Effect::new(move |_| {
        if !is_video() && !url().is_empty() {
            let peaks = ctx.recorded_peaks.get_untracked();
            spawn_local(async move {
                let mod_val = match ctx.recorder_mod.get_untracked() {
                    Some(m) => m,
                    None => match load_recorder_module().await {
                        Ok(m) => {
                            ctx.recorder_mod.set(Some(m.clone()));
                            m
                        }
                        Err(_) => return,
                    },
                };
                TimeoutFuture::new(60).await;
                if let Ok(ok_js) = call_js_async(
                    &mod_val,
                    "mountReviewWaveSurfer",
                    &[
                        "guest-review-ws".into(),
                        "guest-review-audio".into(),
                        to_js_value(&peaks),
                    ],
                )
                .await
                {
                    ws_mounted.set(ok_js.as_bool().unwrap_or(false));
                }
            });
        }
    });

    let replay = move |_| {
        let el_id = if is_video() {
            "guest-review-video"
        } else {
            "guest-review-audio"
        };
        if let Some(doc) = web_sys::window().and_then(|w| w.document())
            && let Some(el) = doc.get_element_by_id(el_id)
            && let Ok(media) = el.dyn_into::<HtmlMediaElement>()
        {
            media.set_current_time(0.0);
            let _ = media.play();
        }
    };

    let send_now = move |_| {
        if !consent.get_untracked() {
            toast.push_err("Merci de cocher la case d'autorisation pour envoyer votre message.");
            return;
        }
        ctx.step.set(GuestStep::Upload);
    };

    view! {
        <section class="guest-stage">
            <div class="surface-card" style="padding:1.5rem 1.25rem;display:flex;flex-direction:column;gap:1rem;">
                <div>
                    <h1 class="guest-h1" style="margin-bottom:0.25rem;">"Écoutez votre message"</h1>
                    <p class="guest-reassure">
                        "Durée : " <strong>{move || format_duration_short(ctx.recorded_duration.get() as f64)}</strong>
                    </p>
                </div>

                <Show
                    when=is_video
                    fallback=move || view! {
                        <div class="surface-card" style="padding:0.9rem;background:var(--surface-soft);">
                            <div
                                id="guest-review-ws"
                                style=move || if ws_mounted.get() { "width:100%;min-height:48px;margin-bottom:0.5rem;" } else { "display:none;" }
                            ></div>
                            <audio id="guest-review-audio" controls preload="metadata" src=url style="width:100%;"></audio>
                        </div>
                    }
                >
                    <video
                        id="guest-review-video"
                        controls
                        playsinline
                        preload="metadata"
                        src=url
                        style="width:100%;border-radius:16px;background:#14121F;max-height:320px;"
                    ></video>
                </Show>

                <label style="display:flex;align-items:flex-start;gap:0.65rem;cursor:pointer;min-height:48px;padding:0.4rem 0;">
                    <input
                        type="checkbox"
                        class="checkbox-touch"
                        prop:checked=move || consent.get()
                        on:change=move |ev| consent.set(event_target_checked(&ev))
                    />
                    <span style="font-size:0.95rem;">
                        "J'accepte qu'Amir et Leslie utilisent mon message pour leur montage souvenir."
                    </span>
                </label>
            </div>

            <div class="guest-thumb-cta">
                <button type="button" class="btn btn-primary guest-btn-xl" on:click=send_now>
                    "Envoyer à Amir & Leslie"
                </button>
                <div style="display:grid;grid-template-columns:1fr 1fr;gap:0.65rem;">
                    <button type="button" class="btn btn-soft" style="min-height:48px;" on:click=replay>
                        <IconPlay />
                        <span>"Réécouter"</span>
                    </button>
                    <button
                        type="button"
                        class="btn btn-outline"
                        style="min-height:48px;"
                        on:click=move |_| restart_confirm_open.set(true)
                    >
                        <IconRotateCcw />
                        <span>"Recommencer"</span>
                    </button>
                </div>
            </div>

            // Modale de confirmation légère pour Recommencer (glass autorisé sur la barre d'actions de confirmation)
            <Show when=move || restart_confirm_open.get()>
                <div class="modal-backdrop" role="dialog" aria-modal="true" on:click=move |_| restart_confirm_open.set(false)>
                    <div class="modal-card" style="background:var(--surface);border:1px solid var(--border);padding:1.5rem;" on:click=move |ev| ev.stop_propagation()>
                        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:0.5rem;">
                            <h2>"Recommencer ?"</h2>
                            <button type="button" class="icon-btn" on:click=move |_| restart_confirm_open.set(false) aria-label="Fermer">
                                <IconX />
                            </button>
                        </div>
                        <p style="color:var(--text-muted);margin-top:0;">
                            "Votre prise actuelle sera effacée pour en enregistrer une nouvelle."
                        </p>
                        <div class="glass-surface guest-modal-actions" style="display:flex;gap:0.65rem;justify-content:flex-end;padding:0.75rem;border-radius:var(--radius-md);margin-top:1rem;">
                            <button type="button" class="btn btn-outline" on:click=move |_| restart_confirm_open.set(false)>
                                "Garder"
                            </button>
                            <button
                                type="button"
                                class="btn btn-primary"
                                on:click=move |_| {
                                    restart_confirm_open.set(false);
                                    ctx.step.set(GuestStep::Format);
                                }
                            >
                                "Oui, recommencer"
                            </button>
                        </div>
                    </div>
                </div>
            </Show>
        </section>
    }
}

#[derive(Serialize)]
struct JsUploadParams {
    #[serde(rename = "guestName")]
    guest_name: String,
    relation: Option<String>,
    #[serde(rename = "mediaType")]
    media_type: String,
    #[serde(rename = "durationSeconds")]
    duration_seconds: i32,
    #[serde(rename = "themePrompt")]
    theme_prompt: Option<String>,
    #[serde(rename = "editToken")]
    edit_token: Option<String>,
    #[serde(rename = "replaceMessageId")]
    replace_message_id: Option<uuid::Uuid>,
    #[serde(rename = "guestSlug")]
    guest_slug: Option<String>,
    honeypot: String,
    peaks: Vec<f32>,
}

#[component]
pub fn UploadStep(ctx: GuestContext) -> impl IntoView {
    let progress = RwSignal::new(5i32);
    let error_msg = RwSignal::new(Option::<String>::None);
    let uploading = RwSignal::new(false);

    let run_upload = move || {
        if uploading.get_untracked() {
            return;
        }
        uploading.set(true);
        error_msg.set(None);
        progress.set(6);

        let params = JsUploadParams {
            guest_name: ctx.guest_name.get_untracked(),
            relation: ctx.relation.get_untracked(),
            media_type: if ctx.media_type.get_untracked() == MediaType::Video {
                "video".to_string()
            } else {
                "audio".to_string()
            },
            duration_seconds: ctx.recorded_duration.get_untracked().max(1),
            theme_prompt: ctx.theme_prompt.get_untracked(),
            edit_token: ctx.edit_token.get_untracked(),
            replace_message_id: ctx.replace_message_id.get_untracked(),
            guest_slug: ctx.guest_slug.get_untracked(),
            honeypot: ctx.honeypot.get_untracked(),
            peaks: ctx.recorded_peaks.get_untracked(),
        };

        spawn_local(async move {
            let mod_val = match ctx.recorder_mod.get_untracked() {
                Some(m) => m,
                None => match load_recorder_module().await {
                    Ok(m) => {
                        ctx.recorder_mod.set(Some(m.clone()));
                        m
                    }
                    Err(e) => {
                        uploading.set(false);
                        error_msg.set(Some(e));
                        return;
                    }
                },
            };

            let on_prog = make_cb_f64(move |pct| {
                progress.set(pct as i32);
            });

            let res = call_js_async(
                &mod_val,
                "uploadCurrentDraft",
                &[to_js_value(&params), on_prog.as_ref().clone()],
            )
            .await;
            drop(on_prog);

            match res {
                Ok(out) => {
                    if let Some(tok) = get_str_prop(&out, "editToken") {
                        ctx.edit_token.set(Some(tok));
                    }
                    ctx.last_sent_signed_url.set(get_str_prop(&out, "signedUrl"));
                    ctx.pending_draft_available.set(false);
                    uploading.set(false);
                    ctx.step.set(GuestStep::ThankYou);
                }
                Err(err_text) => {
                    uploading.set(false);
                    error_msg.set(Some(err_text));
                }
            }
        });
    };

    Effect::new(move |_| {
        run_upload();
    });

    view! {
        <section class="guest-stage">
            <div class="surface-card" style="padding:2rem 1.4rem;text-align:center;display:flex;flex-direction:column;gap:1rem;">
                <h1 class="guest-h1">"Envoi en cours..."</h1>
                <p class="guest-reassure">
                    "Envoi en cours, gardez cette page ouverte. Votre message est également protégé sur votre appareil jusqu'à confirmation."
                </p>

                <div class="progress-track" role="progressbar" aria-valuenow=move || progress.get().to_string() aria-valuemin="0" aria-valuemax="100">
                    <div class="progress-fill" style=move || format!("width:{}%;", progress.get())></div>
                </div>

                <div style="font-family:var(--font-serif);font-size:1.5rem;font-weight:600;">
                    {move || format!("{} %", progress.get())}
                </div>

                <Show when=move || error_msg.get().is_some()>
                    <div class="pin-error-box" role="alert">
                        {move || error_msg.get().unwrap_or_default()}
                    </div>
                    <button type="button" class="btn btn-primary guest-btn-xl" on:click=move |_| run_upload()>
                        "Réessayer l'envoi"
                    </button>
                </Show>
            </div>
        </section>
    }
}

#[component]
pub fn ThankYouStep(ctx: GuestContext, toast: ToastState) -> impl IntoView {
    let first_name = move || {
        let n = ctx.guest_name.get();
        n.split_whitespace().next().unwrap_or(&n).to_string()
    };
    let couple = move || {
        ctx.config
            .get()
            .map(|c| format!("{} & {}", c.partner_one, c.partner_two))
            .unwrap_or_else(|| "Amir & Leslie".to_string())
    };
    let show_player = RwSignal::new(false);
    let can_add_more = RwSignal::new(true);

    // Recharge les messages envoyés pour permettre l'écoute / modification / 2e message
    Effect::new(move |_| {
        if let Some(tok) = ctx.edit_token.get() {
            spawn_local(async move {
                if let Ok(res) = crate::client::guest::api::get_my_messages(&tok).await {
                    can_add_more.set(res.items.len() < res.max_messages_per_guest as usize);
                    ctx.my_messages.set(res.items);
                }
            });
        }
    });

    let share_now = move |_| {
        let couple_str = couple();
        let slug = ctx
            .config
            .get_untracked()
            .map(|c| c.public_slug)
            .unwrap_or_else(|| "amir-et-leslie".to_string());
        let origin = web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .unwrap_or_default();
        let share_url = format!("{origin}/{slug}");
        let title = format!("Un message pour {couple_str} 💌");
        let text = format!("Laissez un message vocal ou vidéo pour le mariage de {couple_str} !");

        spawn_local(async move {
            let mod_val = match ctx.recorder_mod.get_untracked() {
                Some(m) => m,
                None => match load_recorder_module().await {
                    Ok(m) => m,
                    Err(_) => return,
                },
            };
            if let Ok(res) = call_js_async(
                &mod_val,
                "shareInviteLink",
                &[title.into(), text.into(), share_url.into()],
            )
            .await
                && res.as_string().as_deref() == Some("copied")
            {
                toast.push_ok("Lien copié pour le partager à vos proches !");
            }
        });
    };

    let last_msg_id = move || ctx.my_messages.with(|l| l.first().map(|m| m.message.id));

    view! {
        <section class="guest-stage">
            <div class="surface-card" style="padding:2rem 1.4rem;text-align:center;display:flex;flex-direction:column;gap:1rem;">
                <div class="thank-you-hearts" aria-hidden="true">
                    <span>"♡"</span><span>"💌"</span><span>"♡"</span>
                </div>

                <h1 class="guest-h1">
                    "Merci " {first_name} " ! Votre message fera battre le cœur d'" {couple} " ❤️"
                </h1>

                <p class="guest-reassure">
                    "Votre vœu est bien enregistré et gardé précieusement pour leur montage souvenir."
                </p>

                <Show when=move || show_player.get()>
                    {move || ctx.last_sent_signed_url.get().map(|url| {
                        let is_vid = ctx.media_type.get() == MediaType::Video;
                        view! {
                            <div class="surface-card" style="padding:0.85rem;background:var(--surface-soft);">
                                {if is_vid {
                                    view! { <video controls autoplay playsinline src=url style="width:100%;border-radius:12px;max-height:240px;"></video> }.into_any()
                                } else {
                                    view! { <audio controls autoplay src=url style="width:100%;"></audio> }.into_any()
                                }}
                            </div>
                        }
                    })}
                </Show>

                <div class="guest-thumb-cta">
                    <button
                        type="button"
                        class="btn btn-primary guest-btn-xl"
                        on:click=move |_| show_player.update(|b| *b = !*b)
                    >
                        <IconPlay />
                        <span>{move || if show_player.get() { "Masquer le lecteur" } else { "Écouter mon message" }}</span>
                    </button>

                    <button
                        type="button"
                        class="btn btn-soft guest-btn-xl"
                        on:click=move |_| {
                            ctx.replace_message_id.set(last_msg_id());
                            ctx.step.set(GuestStep::Format);
                        }
                    >
                        "Modifier / remplacer mon message"
                    </button>

                    <Show when=move || can_add_more.get()>
                        <button
                            type="button"
                            class="btn btn-outline guest-btn-xl"
                            on:click=move |_| {
                                ctx.replace_message_id.set(None);
                                ctx.step.set(GuestStep::Format);
                            }
                        >
                            "Enregistrer un deuxième message"
                        </button>
                    </Show>

                    <button type="button" class="btn btn-ghost guest-btn-xl" on:click=share_now>
                        <IconCopy />
                        <span>"Partager le lien à un autre invité"</span>
                    </button>
                </div>
            </div>
        </section>
    }
}
