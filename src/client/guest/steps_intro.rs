use chrono::Utc;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;

use crate::client::components::icons::{IconCopy, IconMic, IconPlay, IconTrash, IconVideo};
use crate::client::components::ornament::OrnamentDivider;
use crate::client::guest::api::{
    call_js_async, get_bool_prop, get_f64_prop, get_peaks_prop, get_str_prop, load_recorder_module,
};
use crate::client::guest::state::{GuestContext, GuestStep};
use crate::client::state::toast::ToastState;
use crate::shared::format::{format_date_fr, format_duration_hms, sanitize_guest_name};
use crate::shared::models::{CollectionState, MediaType};

#[component]
pub fn InAppGateStep(
    ctx: GuestContext,
    toast: ToastState,
    on_pick_file: Callback<web_sys::File>,
) -> impl IntoView {
    let app_name = move || {
        ctx.in_app_browser
            .get()
            .unwrap_or_else(|| "cette application".to_string())
    };

    let copy_url = move |_| {
        if let Some(win) = web_sys::window()
            && let Ok(href) = win.location().href()
        {
            let promise = win.navigator().clipboard().write_text(&href);
            spawn_local(async move {
                if wasm_bindgen_futures::JsFuture::from(promise).await.is_ok() {
                    toast.push_ok("Lien copié ! Ouvrez Safari ou Chrome pour le coller.");
                }
            });
        }
    };

    view! {
        <section class="guest-stage">
            <div class="surface-card" style="padding:1.75rem 1.4rem;text-align:center;">
                <h1 class="guest-couple-title" style="font-size:2.6rem;">"Amir & Leslie"</h1>
                <OrnamentDivider />
                <h2 class="guest-h1" style="font-size:1.65rem;margin-bottom:0.75rem;">
                    "Ouvrez ce lien dans votre navigateur"
                </h2>
                <p style="color:var(--text-muted);margin:0 0 1rem;">
                    "Le navigateur intégré de " <strong>{app_name}</strong>
                    " bloque souvent le microphone et la caméra."
                </p>

                <Show
                    when=move || ctx.is_ios.get()
                    fallback=move || view! {
                        <p style="background:var(--surface-soft);padding:0.85rem 1rem;border-radius:var(--radius-md);font-size:0.95rem;">
                            "Touchez les trois points " <strong>"⋮"</strong> " en haut à droite, puis choisissez "
                            <strong>"« Ouvrir dans Chrome »"</strong> "."
                        </p>
                    }
                >
                    <p style="background:var(--surface-soft);padding:0.85rem 1rem;border-radius:var(--radius-md);font-size:0.95rem;">
                        "Touchez le bouton " <strong>"Partager / Safari"</strong> " (en bas à droite ou en haut) puis choisissez "
                        <strong>"« Ouvrir dans Safari »"</strong> "."
                    </p>
                </Show>

                <div class="guest-thumb-cta" style="margin-top:1.25rem;">
                    {move || ctx.android_intent_url.get().map(|intent| view! {
                        <a href=intent class="btn btn-primary guest-btn-xl">
                            "Ouvrir dans Chrome"
                        </a>
                    })}

                    <button type="button" class="btn btn-primary guest-btn-xl" on:click=copy_url>
                        <IconCopy />
                        <span>"Copier le lien"</span>
                    </button>

                    <label class="btn btn-soft guest-btn-xl" style="cursor:pointer;">
                        <span>"Ou importer une vidéo / un vocal"</span>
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

                    <button
                        type="button"
                        class="btn btn-ghost"
                        on:click=move |_| ctx.step.set(GuestStep::Welcome)
                    >
                        "Continuer quand même"
                    </button>
                </div>
            </div>
        </section>
    }
}

#[component]
pub fn CollectionClosedStep(ctx: GuestContext) -> impl IntoView {
    let couple = move || {
        ctx.config
            .get()
            .map(|c| format!("{} & {}", c.partner_one, c.partner_two))
            .unwrap_or_else(|| "Amir & Leslie".to_string())
    };
    let is_before = move || {
        ctx.config
            .get()
            .map(|c| c.collection_state == CollectionState::BeforeOpen)
            .unwrap_or(false)
    };
    let opens_info = move || {
        ctx.config.get().and_then(|c| c.opens_at).map(|dt| {
            let days = (dt.date_naive() - Utc::now().date_naive()).num_days().max(0);
            (format_date_fr(dt), days)
        })
    };

    view! {
        <section class="guest-stage">
            <div class="surface-card" style="padding:2.25rem 1.5rem;text-align:center;">
                <h1 class="guest-couple-title">{couple}</h1>
                <OrnamentDivider />
                <Show
                    when=is_before
                    fallback=move || view! {
                        <div>
                            <h2 class="guest-h1" style="margin-bottom:0.75rem;">
                                "Les messages sont clos, merci infiniment ❤️"
                            </h2>
                            <p class="guest-reassure">
                                "Tous vos mots précieux ont bien été recueillis pour leur grand jour."
                            </p>
                        </div>
                    }
                >
                    <div>
                        <h2 class="guest-h1" style="margin-bottom:0.75rem;">
                            "Un peu de patience..."
                        </h2>
                        {move || opens_info().map(|(date_str, days)| view! {
                            <div>
                                <p style="font-family:var(--font-serif);font-size:2.4rem;font-weight:600;margin:0.5rem 0;color:var(--primary-ink);">
                                    {if days == 0 { "Très bientôt".to_string() } else { format!("J-{days}") }}
                                </p>
                                <p class="guest-reassure">
                                    "Revenez à partir du " <strong>{date_str}</strong>
                                    " pour laisser votre message à " {couple} "."
                                </p>
                            </div>
                        })}
                    </div>
                </Show>
            </div>
        </section>
    }
}

#[component]
pub fn WelcomeStep(ctx: GuestContext) -> impl IntoView {
    let couple = move || {
        ctx.config
            .get()
            .map(|c| format!("{} & {}", c.partner_one, c.partner_two))
            .unwrap_or_else(|| "Amir & Leslie".to_string())
    };
    let welcome = move || {
        ctx.config
            .get()
            .map(|c| c.welcome_message)
            .unwrap_or_else(|| "Vos proches ont des choses à vous dire".to_string())
    };

    view! {
        <section class="guest-stage">
            {move || ctx.config.get().and_then(|c| c.cover_url).map(|url| {
                let bg = format!("background-image: url('{url}');");
                view! { <div class="guest-cover-backdrop" style=bg aria-hidden="true"></div> }
            })}

            <div class="guest-welcome-card glass-surface">
                <h1 class="guest-couple-title">{couple}</h1>
                <h2 class="guest-h1">"Laissez-leur un message de votre voix"</h2>
                <p style="margin:0;font-size:1.05rem;">{welcome}</p>
                <OrnamentDivider />
                <p class="guest-reassure">
                    "Ça prend 2 minutes. Vous pouvez recommencer autant de fois que vous voulez."
                </p>

                <div class="guest-thumb-cta">
                    <button
                        type="button"
                        class="btn btn-primary guest-btn-xl"
                        on:click=move |_| {
                            ctx.replace_message_id.set(None);
                            ctx.step.set(GuestStep::Name);
                        }
                    >
                        "Commencer"
                    </button>
                    <p class="guest-privacy-note">
                        "Votre message n'est écouté que par " {couple} "."
                    </p>
                </div>
            </div>
        </section>
    }
}

#[component]
pub fn ReturningGuestStep(ctx: GuestContext, toast: ToastState) -> impl IntoView {
    let first_name = move || {
        let n = ctx.guest_name.get();
        let trimmed = n.trim();
        if trimmed.is_empty() {
            ctx.my_messages
                .with(|list| list.first().map(|m| m.message.guest_name.clone()))
                .unwrap_or_default()
        } else {
            trimmed.split_whitespace().next().unwrap_or(trimmed).to_string()
        }
    };
    let max_msgs = move || {
        ctx.config
            .get()
            .map(|c| c.max_messages_per_guest as usize)
            .unwrap_or(2)
    };
    let is_open = move || {
        ctx.config
            .get()
            .map(|c| c.collection_state == CollectionState::Open)
            .unwrap_or(true)
    };
    let playing_id = RwSignal::new(Option::<uuid::Uuid>::None);

    let delete_msg = move |id: uuid::Uuid| {
        let Some(tok) = ctx.edit_token.get_untracked() else {
            return;
        };
        spawn_local(async move {
            match crate::client::guest::api::delete_my_message(id, &tok).await {
                Ok(_) => {
                    toast.push_ok("Votre message a bien été supprimé.");
                    ctx.my_messages.update(|list| list.retain(|i| i.message.id != id));
                    if ctx.my_messages.with_untracked(|l| l.is_empty()) {
                        ctx.step.set(GuestStep::Welcome);
                    }
                }
                Err(err) => toast.push_err(err.message),
            }
        });
    };

    view! {
        <section class="guest-stage">
            <div class="surface-card" style="padding:1.65rem 1.35rem;">
                <h1 class="guest-h1" style="margin-bottom:0.5rem;">
                    "Bonjour " {first_name} " !"
                </h1>
                <p class="guest-reassure" style="margin-bottom:1.15rem;">
                    "Vous avez déjà laissé un message. Voulez-vous l'écouter, le remplacer ou en ajouter un ?"
                </p>

                <div style="display:flex;flex-direction:column;gap:0.85rem;">
                    <For
                        each=move || ctx.my_messages.get()
                        key=|item| item.message.id
                        children=move |item| {
                            let id = item.message.id;
                            let url = item.signed_url.clone();
                            let dur = format_duration_hms(item.message.duration_seconds as i64);
                            let is_video = item.message.media_type == MediaType::Video;
                            let gname = item.message.guest_name.clone();
                            view! {
                                <div class="surface-card" style="padding:1rem;background:var(--surface-soft);">
                                    <div style="display:flex;align-items:center;justify-content:space-between;gap:0.75rem;">
                                        <div>
                                            <div style="font-weight:600;">{gname}</div>
                                            <div style="font-size:0.86rem;color:var(--text-muted);">
                                                {if is_video { "Vidéo · " } else { "Vocal · " }} {dur}
                                            </div>
                                        </div>
                                        <div style="display:flex;gap:0.45rem;">
                                            <button
                                                type="button"
                                                class="icon-btn"
                                                aria-label="Écouter mon message"
                                                on:click=move |_| {
                                                    if playing_id.get_untracked() == Some(id) {
                                                        playing_id.set(None);
                                                    } else {
                                                        playing_id.set(Some(id));
                                                    }
                                                }
                                            >
                                                <IconPlay />
                                            </button>
                                            <Show when=is_open>
                                                <button
                                                    type="button"
                                                    class="icon-btn"
                                                    aria-label="Supprimer ce message"
                                                    on:click=move |_| delete_msg(id)
                                                >
                                                    <IconTrash />
                                                </button>
                                            </Show>
                                        </div>
                                    </div>

                                    <Show when=move || playing_id.get() == Some(id)>
                                        <div style="margin-top:0.75rem;">
                                            {if is_video {
                                                view! { <video controls autoplay playsinline src=url.clone() style="width:100%;border-radius:12px;max-height:240px;"></video> }.into_any()
                                            } else {
                                                view! { <audio controls autoplay src=url.clone() style="width:100%;"></audio> }.into_any()
                                            }}
                                        </div>
                                    </Show>

                                    <Show when=is_open>
                                        <div style="margin-top:0.75rem;">
                                            <button
                                                type="button"
                                                class="btn btn-outline"
                                                style="width:100%;"
                                                on:click=move |_| {
                                                    ctx.replace_message_id.set(Some(id));
                                                    ctx.step.set(GuestStep::Format);
                                                }
                                            >
                                                "Remplacer ce message"
                                            </button>
                                        </div>
                                    </Show>
                                </div>
                            }
                        }
                    />
                </div>

                <Show when=move || { is_open() && ctx.my_messages.with(|l| l.len()) < max_msgs() }>
                    <div class="guest-thumb-cta" style="margin-top:1.25rem;">
                        <button
                            type="button"
                            class="btn btn-primary guest-btn-xl"
                            on:click=move |_| {
                                ctx.replace_message_id.set(None);
                                ctx.step.set(GuestStep::Name);
                            }
                        >
                            "Ajouter un autre message"
                        </button>
                    </div>
                </Show>
            </div>
        </section>
    }
}

#[component]
pub fn NameStep(ctx: GuestContext) -> impl IntoView {
    let touched = RwSignal::new(false);
    let validation_err = Signal::derive(move || {
        let name = ctx.guest_name.get();
        if !touched.get() && name.trim().is_empty() {
            return None;
        }
        sanitize_guest_name(&name).err().map(|s| s.to_string())
    });

    let relations = ["Famille", "Ami(e)", "Collègue", "Autre"];

    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        touched.set(true);
        match sanitize_guest_name(&ctx.guest_name.get_untracked()) {
            Ok(clean) => {
                ctx.guest_name.set(clean);
                ctx.save_name_to_storage();
                ctx.step.set(GuestStep::Format);
            }
            Err(_) => {}
        }
    };

    view! {
        <form class="guest-stage" on:submit=submit>
            <div class="surface-card" style="padding:1.65rem 1.35rem;display:flex;flex-direction:column;gap:1.15rem;">
                <div>
                    <h1 class="guest-h1" style="margin-bottom:0.4rem;">"Comment vous appelez-vous ?"</h1>
                    <p class="guest-reassure">"Pour qu'Amir et Leslie sachent qui leur parle."</p>
                </div>

                <div>
                    <label for="guest-fullname" style="display:block;font-weight:600;margin-bottom:0.4rem;">
                        "Votre prénom et nom"
                    </label>
                    <input
                        id="guest-fullname"
                        type="text"
                        class="guest-input"
                        autofocus
                        autocomplete="off"
                        autocapitalize="words"
                        maxlength="60"
                        placeholder="Ex. Marie Dupont"
                        prop:value=move || ctx.guest_name.get()
                        on:input=move |ev| {
                            touched.set(true);
                            ctx.guest_name.set(event_target_value(&ev));
                        }
                    />
                    // Champ honeypot invisible anti-robot
                    <input
                        type="text"
                        tabindex="-1"
                        autocomplete="off"
                        class="honeypot-field"
                        aria-hidden="true"
                        prop:value=move || ctx.honeypot.get()
                        on:input=move |ev| ctx.honeypot.set(event_target_value(&ev))
                    />
                    <Show when=move || validation_err.get().is_some()>
                        <p role="alert" style="color:var(--primary-ink);margin:0.45rem 0 0;font-size:0.95rem;">
                            "Dites-nous qui vous êtes 😊 (" {move || validation_err.get().unwrap_or_default()} ")"
                        </p>
                    </Show>
                </div>

                <div>
                    <div style="font-weight:600;margin-bottom:0.5rem;">
                        "Votre lien avec les mariés "
                        <span style="color:var(--text-muted);font-weight:400;">"(optionnel)"</span>
                    </div>
                    <div class="guest-pill-grid" role="group" aria-label="Votre lien avec les mariés">
                        {relations.into_iter().map(|rel| {
                            let r1 = rel.to_string();
                            let r2 = rel.to_string();
                            view! {
                                <button
                                    type="button"
                                    class={move || {
                                        if ctx.relation.get().as_deref() == Some(r2.as_str()) {
                                            "guest-pill is-selected"
                                        } else {
                                            "guest-pill"
                                        }
                                    }}
                                    on:click=move |_| {
                                        let cur = ctx.relation.get_untracked();
                                        if cur.as_deref() == Some(r1.as_str()) {
                                            ctx.relation.set(None);
                                        } else {
                                            ctx.relation.set(Some(r1.clone()));
                                        }
                                    }
                                >
                                    {rel}
                                </button>
                            }
                        }).collect_view()}
                    </div>
                </div>
            </div>

            <div class="guest-thumb-cta">
                <button type="submit" class="btn btn-primary guest-btn-xl">
                    "Continuer"
                </button>
            </div>
        </form>
    }
}

#[component]
pub fn FormatStep(ctx: GuestContext, toast: ToastState) -> impl IntoView {
    let themes = move || {
        ctx.config
            .get()
            .map(|c| c.suggested_themes)
            .unwrap_or_default()
    };
    let max_dur_label = move || {
        let secs = ctx.config.get().map(|c| c.max_duration_seconds).unwrap_or(120);
        format_duration_hms(secs as i64)
    };

    let choose_format = move |media: MediaType| {
        ctx.media_type.set(media);
        ctx.permission_error.set(None);
        ctx.step.set(GuestStep::Permission);
    };

    let handle_file_import = move |file: web_sys::File| {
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
                &[
                    file.into(),
                    wasm_bindgen::JsValue::from_f64(max_a),
                    wasm_bindgen::JsValue::from_f64(max_v),
                ],
            )
            .await
            {
                Ok(res) => {
                    if !get_bool_prop(&res, "ok") {
                        let msg = get_str_prop(&res, "error")
                            .unwrap_or_else(|| "Fichier non pris en charge.".to_string());
                        toast.push_err(msg);
                        return;
                    }
                    let mt = if get_str_prop(&res, "mediaType").as_deref() == Some("video") {
                        MediaType::Video
                    } else {
                        MediaType::Audio
                    };
                    ctx.media_type.set(mt);
                    ctx.recorded_mime.set(get_str_prop(&res, "mimeType").unwrap_or_else(|| "audio/mp4".to_string()));
                    ctx.recorded_size.set(get_f64_prop(&res, "sizeBytes").unwrap_or(0.0) as i64);
                    ctx.recorded_duration.set(get_f64_prop(&res, "durationSeconds").unwrap_or(15.0) as i32);
                    ctx.preview_url.set(get_str_prop(&res, "objectUrl"));
                    ctx.recorded_peaks.set(get_peaks_prop(&res, "peaks"));
                    ctx.step.set(GuestStep::Review);
                }
                Err(e) => toast.push_err(e),
            }
        });
    };

    view! {
        <section class="guest-stage">
            <div>
                <h1 class="guest-h1" style="margin-bottom:0.35rem;">"Comment souhaitez-vous enregistrer ?"</h1>
                <p class="guest-reassure">
                    "Durée conseillée : entre 30 secondes et 1 min 30 (maximum " {max_dur_label} ")."
                </p>
            </div>

            <div class="format-choice-grid">
                <button
                    type="button"
                    class="format-card"
                    on:click=move |_| choose_format(MediaType::Audio)
                >
                    <span class="format-card-icon"><IconMic /></span>
                    <div>
                        <div style="font-weight:600;font-size:1.1rem;">"Message vocal"</div>
                        <div style="color:var(--text-muted);font-size:0.9rem;">"Le plus simple · Idéal si vous êtes timide"</div>
                    </div>
                </button>

                <button
                    type="button"
                    class="format-card"
                    on:click=move |_| choose_format(MediaType::Video)
                >
                    <span class="format-card-icon"><IconVideo /></span>
                    <div>
                        <div style="font-weight:600;font-size:1.1rem;">"Message vidéo"</div>
                        <div style="color:var(--text-muted);font-size:0.9rem;">"Le plus touchant · Avec votre caméra"</div>
                    </div>
                </button>
            </div>

            <div class="surface-card" style="padding:1.15rem;">
                <div style="font-weight:600;margin-bottom:0.6rem;">"Besoin d'inspiration ?"</div>
                <div class="guest-pill-grid">
                    <For
                        each=themes
                        key=|t| t.clone()
                        children=move |theme| {
                            let t1 = theme.clone();
                            let t2 = theme.clone();
                            view! {
                                <button
                                    type="button"
                                    class={move || {
                                        if ctx.theme_prompt.get().as_deref() == Some(t2.as_str()) {
                                            "guest-pill is-selected"
                                        } else {
                                            "guest-pill"
                                        }
                                    }}
                                    on:click=move |_| {
                                        if ctx.theme_prompt.get_untracked().as_deref() == Some(t1.as_str()) {
                                            ctx.theme_prompt.set(None);
                                        } else {
                                            ctx.theme_prompt.set(Some(t1.clone()));
                                        }
                                    }
                                >
                                    {theme}
                                </button>
                            }
                        }
                    />
                </div>
            </div>

            <div class="surface-card" style="padding:1rem 1.15rem;font-size:0.92rem;color:var(--text-muted);display:flex;flex-direction:column;gap:0.35rem;">
                <div>"• Trouvez un endroit calme"</div>
                <div>"• Parlez comme si vous leur parliez en face"</div>
                <div>"• Tenez le téléphone à l'horizontale pour la vidéo"</div>
            </div>

            <div style="text-align:center;">
                <label class="btn btn-outline" style="width:100%;cursor:pointer;">
                    <span>"J'ai déjà un enregistrement"</span>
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
                                handle_file_import(file);
                            }
                        }
                    />
                </label>
            </div>
        </section>
    }
}
