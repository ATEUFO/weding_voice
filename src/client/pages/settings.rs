use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;

use crate::client::api;
use crate::client::components::icons::IconDownload;
use crate::client::components::ornament::OrnamentDivider;
use crate::client::components::shell::AdminShell;
use crate::client::state::theme::ThemeState;
use crate::client::state::toast::ToastState;
use crate::shared::models::{
    PinChangeRequest, ThemeOverrides, WeddingConfigPatchRequest, ZipDownloadRequest, ZipScope,
};

fn date_to_input(dt: Option<DateTime<Utc>>) -> String {
    dt.map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

fn input_to_utc(val: &str) -> Option<DateTime<Utc>> {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return None;
    }
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(12, 0, 0))
        .map(|ndt| Utc.from_utc_datetime(&ndt))
}

#[component]
pub fn SettingsPage() -> impl IntoView {
    let theme = expect_context::<ThemeState>();
    let toast = expect_context::<ToastState>();

    let loading = RwSignal::new(true);
    let saving_cfg = RwSignal::new(false);
    let saving_pin = RwSignal::new(false);
    let uploading_cover = RwSignal::new(false);
    let backup_busy = RwSignal::new(false);

    let partner_one = RwSignal::new("Amir".to_string());
    let partner_two = RwSignal::new("Leslie".to_string());
    let wedding_date = RwSignal::new(String::new());
    let welcome_message = RwSignal::new(String::new());
    let opens_at = RwSignal::new(String::new());
    let closes_at = RwSignal::new(String::new());
    let max_duration = RwSignal::new("120".to_string());
    let max_per_guest = RwSignal::new("2".to_string());
    let public_slug = RwSignal::new("amir-et-leslie".to_string());
    let cover_signed_url = RwSignal::new(Option::<String>::None);

    let surprise_enabled = RwSignal::new(false);
    let surprise_date = RwSignal::new(String::new());

    let current_pin = RwSignal::new(String::new());
    let new_pin = RwSignal::new(String::new());
    let confirm_pin = RwSignal::new(String::new());

    Effect::new(move |_| {
        spawn_local(async move {
            match api::get_config().await {
                Ok(cfg) => {
                    partner_one.set(cfg.partner_one);
                    partner_two.set(cfg.partner_two);
                    wedding_date.set(date_to_input(Some(cfg.wedding_date)));
                    welcome_message.set(cfg.welcome_message);
                    opens_at.set(date_to_input(cfg.opens_at));
                    closes_at.set(date_to_input(cfg.closes_at));
                    max_duration.set(cfg.max_duration_seconds.to_string());
                    max_per_guest.set(cfg.max_messages_per_guest.to_string());
                    public_slug.set(cfg.public_slug);
                    cover_signed_url.set(cfg.cover_signed_url);
                    if let Some(su) = cfg.surprise_until {
                        surprise_enabled.set(true);
                        surprise_date.set(date_to_input(Some(su)));
                    }
                }
                Err(err) => toast.push_err(err.message),
            }
            loading.set(false);
        });
    });

    let save_config = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        saving_cfg.set(true);

        let dur = max_duration
            .get_untracked()
            .parse::<i32>()
            .unwrap_or(120)
            .clamp(15, 600);
        let su = if surprise_enabled.get_untracked() {
            input_to_utc(&surprise_date.get_untracked())
        } else {
            None
        };

        let max_g = max_per_guest
            .get_untracked()
            .parse::<i32>()
            .unwrap_or(2)
            .clamp(1, 10);

        let patch = WeddingConfigPatchRequest {
            partner_one: Some(partner_one.get_untracked()),
            partner_two: Some(partner_two.get_untracked()),
            wedding_date: input_to_utc(&wedding_date.get_untracked()),
            welcome_message: Some(welcome_message.get_untracked()),
            opens_at: Some(input_to_utc(&opens_at.get_untracked())),
            closes_at: Some(input_to_utc(&closes_at.get_untracked())),
            max_duration_seconds: Some(dur),
            surprise_until: Some(su),
            theme_overrides: Some(ThemeOverrides {
                mode: theme.mode.get_untracked(),
                palette: theme.palette.get_untracked(),
            }),
            suggested_themes: None,
            max_messages_per_guest: Some(max_g),
            public_slug: Some(public_slug.get_untracked()),
        };

        spawn_local(async move {
            match api::patch_config(patch).await {
                Ok(updated) => {
                    cover_signed_url.set(updated.cover_signed_url);
                    toast.push_ok("Paramètres enregistrés avec soin.");
                }
                Err(err) => toast.push_err(err.message),
            }
            saving_cfg.set(false);
        });
    };

    let save_pin = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        saving_pin.set(true);
        let req = PinChangeRequest {
            current_pin: current_pin.get_untracked(),
            new_pin: new_pin.get_untracked(),
            confirm_pin: confirm_pin.get_untracked(),
        };
        spawn_local(async move {
            match api::change_pin(req).await {
                Ok(res) => {
                    toast.push_ok(res.message);
                    current_pin.set(String::new());
                    new_pin.set(String::new());
                    confirm_pin.set(String::new());
                }
                Err(err) => toast.push_err(err.message),
            }
            saving_pin.set(false);
        });
    };

    let on_cover_selected = move |ev: web_sys::Event| {
        if let Some(target) = ev.target()
            && let Ok(input) = target.dyn_into::<web_sys::HtmlInputElement>()
            && let Some(files) = input.files()
            && let Some(file) = files.get(0)
        {
            uploading_cover.set(true);
            spawn_local(async move {
                match api::upload_cover_file(file).await {
                    Ok(cfg) => {
                        cover_signed_url.set(cfg.cover_signed_url);
                        toast.push_ok("Photo de couverture mise à jour.");
                    }
                    Err(err) => toast.push_err(err.message),
                }
                uploading_cover.set(false);
            });
        }
    };

    let save_theme_choice = move |next_mode: Option<String>, next_palette: Option<String>| {
        if let Some(m) = next_mode {
            theme.set_mode(&m);
        }
        if let Some(p) = next_palette {
            theme.set_palette(&p);
        }
        let patch = WeddingConfigPatchRequest {
            partner_one: None,
            partner_two: None,
            wedding_date: None,
            welcome_message: None,
            opens_at: None,
            closes_at: None,
            max_duration_seconds: None,
            surprise_until: None,
            theme_overrides: Some(ThemeOverrides {
                mode: theme.mode.get_untracked(),
                palette: theme.palette.get_untracked(),
            }),
            suggested_themes: None,
            max_messages_per_guest: None,
            public_slug: None,
        };
        spawn_local(async move {
            let _ = api::patch_config(patch).await;
        });
    };

    let download_full_backup = move |_| {
        if backup_busy.get_untracked() {
            return;
        }
        backup_busy.set(true);
        toast.push_ok("Export complet en cours (ZIP + liste.csv)...");
        spawn_local(async move {
            match api::download_zip_archive(ZipDownloadRequest {
                scope: ZipScope::All,
                ids: Vec::new(),
                audio_only: false,
            })
            .await
            {
                Ok(name) => toast.push_ok(format!("Sauvegarde complète téléchargée : {name}")),
                Err(err) => toast.push_err(err.message),
            }
            backup_busy.set(false);
        });
    };

    view! {
        <AdminShell>
            <div class="page-header">
                <div>
                    <h1>"Paramètres & Personnalisation"</h1>
                    <p class="page-subtitle">
                        "Configurez votre mariage, la sécurité du code PIN, l'ambiance visuelle et vos sauvegardes."
                    </p>
                </div>

                <button
                    type="button"
                    class="btn btn-primary"
                    disabled=move || backup_busy.get()
                    on:click=download_full_backup
                >
                    <IconDownload />
                    <span>{move || if backup_busy.get() { "Exportation..." } else { "Tout sauvegarder (ZIP + CSV)" }}</span>
                </button>
            </div>

            <Show
                when=move || !loading.get()
                fallback=move || view! { <div class="skeleton-block" style="height:360px;width:100%;"></div> }
            >
                <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(320px,1fr));gap:1.35rem;">
                    // Bloc 1 : Informations du mariage & Collecte
                    <form class="surface-card" on:submit=save_config style="display:flex;flex-direction:column;gap:1rem;">
                        <h2>"Le mariage & la collecte"</h2>

                        <div style="display:grid;grid-template-columns:1fr 1fr;gap:0.75rem;">
                            <div>
                                <label for="p1-input" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Prénom 1"</label>
                                <input id="p1-input" type="text" class="input" prop:value=move || partner_one.get() on:input=move |ev| partner_one.set(event_target_value(&ev)) />
                            </div>
                            <div>
                                <label for="p2-input" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Prénom 2"</label>
                                <input id="p2-input" type="text" class="input" prop:value=move || partner_two.get() on:input=move |ev| partner_two.set(event_target_value(&ev)) />
                            </div>
                        </div>

                        <div style="display:grid;grid-template-columns:1fr 1fr;gap:0.75rem;">
                            <div>
                                <label for="wdate-input" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Date du mariage"</label>
                                <input id="wdate-input" type="date" class="input" prop:value=move || wedding_date.get() on:input=move |ev| wedding_date.set(event_target_value(&ev)) />
                            </div>
                            <div>
                                <label for="maxdur-input" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Durée max (secondes)"</label>
                                <input id="maxdur-input" type="number" min="15" max="600" class="input" prop:value=move || max_duration.get() on:input=move |ev| max_duration.set(event_target_value(&ev)) />
                            </div>
                        </div>

                        <div>
                            <label for="welcome-input" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Message d'accueil"</label>
                            <textarea id="welcome-input" class="textarea" style="min-height:84px;" prop:value=move || welcome_message.get() on:input=move |ev| welcome_message.set(event_target_value(&ev))></textarea>
                        </div>

                        <div style="display:grid;grid-template-columns:1fr 1fr;gap:0.75rem;">
                            <div>
                                <label for="opens-input" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Ouverture collecte"</label>
                                <input id="opens-input" type="date" class="input" prop:value=move || opens_at.get() on:input=move |ev| opens_at.set(event_target_value(&ev)) />
                            </div>
                            <div>
                                <label for="closes-input" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Fermeture collecte"</label>
                                <input id="closes-input" type="date" class="input" prop:value=move || closes_at.get() on:input=move |ev| closes_at.set(event_target_value(&ev)) />
                            </div>
                        </div>

                        <div style="display:grid;grid-template-columns:1fr 1fr;gap:0.75rem;">
                            <div>
                                <label for="slug-input" style="display:block;font-weight:600;margin-bottom:0.3rem;">"URL courte publique"</label>
                                <input id="slug-input" type="text" class="input" placeholder="amir-et-leslie" prop:value=move || public_slug.get() on:input=move |ev| public_slug.set(event_target_value(&ev)) />
                            </div>
                            <div>
                                <label for="maxguest-input" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Vœux max / appareil"</label>
                                <input id="maxguest-input" type="number" min="1" max="10" class="input" prop:value=move || max_per_guest.get() on:input=move |ev| max_per_guest.set(event_target_value(&ev)) />
                            </div>
                        </div>

                        <div style="padding:0.9rem;border-radius:var(--radius-md);background:var(--surface-soft);border:1px solid var(--border);">
                            <label style="display:flex;align-items:center;gap:0.65rem;cursor:pointer;font-weight:600;">
                                <input
                                    type="checkbox"
                                    class="checkbox-touch"
                                    prop:checked=move || surprise_enabled.get()
                                    on:change=move |ev| surprise_enabled.set(event_target_checked(&ev))
                                />
                                <span>"Mode surprise (masquer les messages jusqu'au jour choisi)"</span>
                            </label>
                            <Show when=move || surprise_enabled.get()>
                                <div style="margin-top:0.65rem;">
                                    <label for="surprise-date" style="display:block;font-size:0.88rem;color:var(--text-muted);margin-bottom:0.3rem;">
                                        "Date de révélation"
                                    </label>
                                    <input
                                        id="surprise-date"
                                        type="date"
                                        class="input"
                                        prop:value=move || surprise_date.get()
                                        on:input=move |ev| surprise_date.set(event_target_value(&ev))
                                    />
                                </div>
                            </Show>
                        </div>

                        <div>
                            <label for="cover-upload" style="display:block;font-weight:600;margin-bottom:0.35rem;">"Photo de couverture (fond flouté du login)"</label>
                            <input id="cover-upload" type="file" accept="image/png,image/jpeg,image/webp" on:change=on_cover_selected />
                            <Show when=move || uploading_cover.get()>
                                <span style="font-size:0.85rem;color:var(--text-muted);">"Téléversement..."</span>
                            </Show>
                            {move || cover_signed_url.get().map(|url| view! {
                                <img src=url alt="Couverture du mariage" style="margin-top:0.6rem;width:100%;max-height:140px;object-fit:cover;border-radius:12px;border:1px solid var(--border);" />
                            })}
                        </div>

                        <button type="submit" class="btn btn-primary" disabled=move || saving_cfg.get()>
                            {move || if saving_cfg.get() { "Enregistrement..." } else { "Enregistrer les réglages" }}
                        </button>
                    </form>

                    <div style="display:flex;flex-direction:column;gap:1.35rem;">
                        // Bloc 2 : Thème & Palettes
                        <section class="surface-card" style="display:flex;flex-direction:column;gap:1rem;">
                            <h2>"Apparence & Palettes"</h2>

                            <div>
                                <div style="font-weight:600;margin-bottom:0.45rem;">"Mode d'affichage"</div>
                                <div class="filter-chips">
                                    {[
                                        ("light", "Clair"),
                                        ("dark", "Sombre"),
                                        ("auto", "Automatique"),
                                    ]
                                    .into_iter()
                                    .map(|(m, label)| {
                                        let m1 = m.to_string();
                                        let m2 = m.to_string();
                                        view! {
                                            <button
                                                type="button"
                                                class=move || if theme.mode.get() == m2 { "chip-btn is-active" } else { "chip-btn" }
                                                on:click=move |_| save_theme_choice(Some(m1.clone()), None)
                                            >
                                                {label}
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                                </div>
                            </div>

                            <div>
                                <div style="font-weight:600;margin-bottom:0.45rem;">"Palette du carnet"</div>
                                <div style="display:flex;flex-direction:column;gap:0.55rem;">
                                    {[
                                        ("ivoire-rose", "Ivoire & Rose", "Papeterie chaude, terracotta rosé & doré champagne", "#FAF6F0", "#C98B7B", "#C9A96E"),
                                        ("sauge-champagne", "Sauge & Champagne", "Albâtre naturel, vert sauge & reflets dorés", "#F6F7F2", "#7E9677", "#C5A668"),
                                        ("nuit-or", "Nuit & Or doux", "Bleu nuit profond & or mat apaisé", "#111019", "#D8BA82", "#312D44"),
                                    ]
                                    .into_iter()
                                    .map(|(id, name, desc, c1, c2, c3)| {
                                        let id1 = id.to_string();
                                        let id2 = id.to_string();
                                        view! {
                                            <button
                                                type="button"
                                                class="surface-card"
                                                style=move || {
                                                    let active = theme.palette.get() == id2;
                                                    if active {
                                                        "text-align:left;cursor:pointer;padding:0.85rem 1rem;border-color:var(--primary);box-shadow:0 0 0 1px var(--primary);"
                                                    } else {
                                                        "text-align:left;cursor:pointer;padding:0.85rem 1rem;"
                                                    }
                                                }
                                                on:click=move |_| save_theme_choice(None, Some(id1.clone()))
                                            >
                                                <div style="display:flex;align-items:center;justify-content:space-between;gap:0.75rem;">
                                                    <div>
                                                        <div style="font-weight:600;">{name}</div>
                                                        <div style="font-size:0.85rem;color:var(--text-muted);">{desc}</div>
                                                    </div>
                                                    <div style="display:flex;gap:0.3rem;flex-shrink:0;" aria-hidden="true">
                                                        <span style=format!("width:18px;height:18px;border-radius:50%;background:{c1};border:1px solid var(--border);")></span>
                                                        <span style=format!("width:18px;height:18px;border-radius:50%;background:{c2};")></span>
                                                        <span style=format!("width:18px;height:18px;border-radius:50%;background:{c3};")></span>
                                                    </div>
                                                </div>
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                                </div>
                            </div>
                        </section>

                        // Bloc 3 : Changement du code PIN
                        <form class="surface-card" on:submit=save_pin style="display:flex;flex-direction:column;gap:0.9rem;">
                            <h2>"Modifier le code PIN"</h2>
                            <p style="margin:0;color:var(--text-muted);font-size:0.92rem;">
                                "Le code PIN à 6 chiffres est partagé entre Amir et Leslie."
                            </p>

                            <div>
                                <label for="pin-old" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Code PIN actuel"</label>
                                <input id="pin-old" type="password" inputmode="numeric" maxlength="6" class="input" required prop:value=move || current_pin.get() on:input=move |ev| current_pin.set(event_target_value(&ev)) />
                            </div>
                            <div style="display:grid;grid-template-columns:1fr 1fr;gap:0.75rem;">
                                <div>
                                    <label for="pin-new" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Nouveau PIN"</label>
                                    <input id="pin-new" type="password" inputmode="numeric" maxlength="6" class="input" required prop:value=move || new_pin.get() on:input=move |ev| new_pin.set(event_target_value(&ev)) />
                                </div>
                                <div>
                                    <label for="pin-confirm" style="display:block;font-weight:600;margin-bottom:0.3rem;">"Confirmer"</label>
                                    <input id="pin-confirm" type="password" inputmode="numeric" maxlength="6" class="input" required prop:value=move || confirm_pin.get() on:input=move |ev| confirm_pin.set(event_target_value(&ev)) />
                                </div>
                            </div>

                            <button type="submit" class="btn btn-soft" disabled=move || saving_pin.get()>
                                {move || if saving_pin.get() { "Mise à jour..." } else { "Mettre à jour le code PIN" }}
                            </button>
                        </form>
                    </div>
                </div>

                <OrnamentDivider />
            </Show>
        </AdminShell>
    }
}
