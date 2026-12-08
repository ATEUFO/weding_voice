use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

use crate::client::api;
use crate::client::components::icons::{IconCopy, IconDownload, IconSearch, IconX};
use crate::client::components::shell::AdminShell;
use crate::client::state::toast::ToastState;
use crate::shared::format::whatsapp_reminder_url;
use crate::shared::models::{Guest, GuestCreateRequest, GuestPatchRequest, GuestStatus};

#[component]
pub fn GuestsPage() -> impl IntoView {
    let toast = expect_context::<ToastState>();

    let loading = RwSignal::new(true);
    let guests = RwSignal::new(Vec::<Guest>::new());
    let public_app_url = RwSignal::new(String::from("http://127.0.0.1:3000"));
    let search = RwSignal::new(String::new());
    let status_filter = RwSignal::new(String::from("all"));

    // Ajout manuel
    let add_modal_open = RwSignal::new(false);
    let new_name = RwSignal::new(String::new());
    let new_email = RwSignal::new(String::new());
    let new_phone = RwSignal::new(String::new());
    let saving = RwSignal::new(false);

    // Import CSV
    let import_modal_open = RwSignal::new(false);
    let csv_text = RwSignal::new(String::new());

    let reload = move || {
        loading.set(true);
        spawn_local(async move {
            match api::list_guests().await {
                Ok(res) => {
                    guests.set(res.items);
                    public_app_url.set(res.public_app_url);
                }
                Err(err) => toast.push_err(err.message),
            }
            loading.set(false);
        });
    };

    Effect::new(move |_| {
        reload();
    });

    let submit_add = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let name = new_name.get_untracked().trim().to_string();
        if name.is_empty() {
            toast.push_err("Merci d'indiquer le nom de l'invité.");
            return;
        }
        saving.set(true);
        let email = new_email.get_untracked();
        let phone = new_phone.get_untracked();
        spawn_local(async move {
            match api::create_guest(GuestCreateRequest {
                name,
                email: Some(email),
                phone: Some(phone),
                status: Some(GuestStatus::Invited),
            })
            .await
            {
                Ok(g) => {
                    toast.push_ok(format!("{} ajouté(e) à la liste.", g.name));
                    new_name.set(String::new());
                    new_email.set(String::new());
                    new_phone.set(String::new());
                    add_modal_open.set(false);
                    reload();
                }
                Err(err) => toast.push_err(err.message),
            }
            saving.set(false);
        });
    };

    let submit_import = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let raw = csv_text.get_untracked();
        if raw.trim().is_empty() {
            toast.push_err("Collez un CSV ou choisissez un fichier .csv.");
            return;
        }
        saving.set(true);
        spawn_local(async move {
            match api::import_guests(raw).await {
                Ok(res) => {
                    toast.push_ok(format!(
                        "{} invité(s) importé(s), {} doublon(s) ignoré(s).",
                        res.imported, res.skipped
                    ));
                    csv_text.set(String::new());
                    import_modal_open.set(false);
                    reload();
                }
                Err(err) => toast.push_err(err.message),
            }
            saving.set(false);
        });
    };

    let copy_link = move |link: String, name: String| {
        spawn_local(async move {
            if let Some(win) = web_sys::window() {
                let clipboard = win.navigator().clipboard();
                let promise = clipboard.write_text(&link);
                if JsFuture::from(promise).await.is_ok() {
                    toast.push_ok(format!("Lien personnel copié pour {name}"));
                    return;
                }
            }
            toast.push_err("Copie automatique refusée par le navigateur.");
        });
    };

    let filtered_guests = Signal::derive(move || {
        let q = search.get().trim().to_ascii_lowercase();
        let sf = status_filter.get();
        guests.with(|list| {
            list.iter()
                .filter(|g| {
                    if !q.is_empty() {
                        let in_name = g.name.to_ascii_lowercase().contains(&q);
                        let in_email = g
                            .email
                            .as_deref()
                            .map(|e| e.to_ascii_lowercase().contains(&q))
                            .unwrap_or(false);
                        if !in_name && !in_email {
                            return false;
                        }
                    }
                    match sf.as_str() {
                        "invited" => g.status == GuestStatus::Invited,
                        "link_sent" => g.status == GuestStatus::LinkSent,
                        "opened" => g.status == GuestStatus::Opened,
                        "recorded" => g.status == GuestStatus::Recorded,
                        _ => true,
                    }
                })
                .cloned()
                .collect::<Vec<_>>()
        })
    });

    view! {
        <AdminShell>
            <div class="page-header">
                <div>
                    <h1>"Invités & Liens d'invitation"</h1>
                    <p class="page-subtitle">
                        {move || {
                            let total = guests.with(|l| l.len());
                            let rec = guests.with(|l| l.iter().filter(|g| g.status == GuestStatus::Recorded).count());
                            format!("{rec} invités sur {total} ont déjà enregistré leur vœu")
                        }}
                    </p>
                </div>

                <div style="display:flex;flex-wrap:wrap;gap:0.65rem;">
                    <a href="/api/admin/guests/export" download="Amir-Leslie_Invites.csv" class="btn btn-outline">
                        <IconDownload />
                        <span>"Exporter CSV"</span>
                    </a>
                    <button type="button" class="btn btn-soft" on:click=move |_| import_modal_open.set(true)>
                        <span>"Importer CSV"</span>
                    </button>
                    <button type="button" class="btn btn-primary" on:click=move |_| add_modal_open.set(true)>
                        <span>"+ Ajouter un invité"</span>
                    </button>
                </div>
            </div>

            <section class="toolbar-panel" aria-label="Filtrer les invités">
                <div class="toolbar-top">
                    <div class="search-box">
                        <IconSearch />
                        <input
                            type="search"
                            class="input"
                            placeholder="Rechercher un invité par nom ou email..."
                            prop:value=move || search.get()
                            on:input=move |ev| search.set(event_target_value(&ev))
                        />
                    </div>
                </div>
                <div class="filter-chips">
                    {[
                        ("all", "Tous"),
                        ("recorded", "A enregistré"),
                        ("opened", "A ouvert"),
                        ("link_sent", "Lien envoyé"),
                        ("invited", "Invité"),
                    ]
                    .into_iter()
                    .map(|(val, label)| {
                        let v1 = val.to_string();
                        let v2 = val.to_string();
                        view! {
                            <button
                                type="button"
                                class=move || if status_filter.get() == v2 { "chip-btn is-active" } else { "chip-btn" }
                                on:click=move |_| status_filter.set(v1.clone())
                            >
                                {label}
                            </button>
                        }
                    })
                    .collect_view()}
                </div>
            </section>

            <Show
                when=move || !loading.get()
                fallback=move || view! { <div class="skeleton-block" style="height:260px;width:100%;"></div> }
            >
                <div class="table-wrap">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>"Invité"</th>
                                <th>"Contact"</th>
                                <th>"Statut"</th>
                                <th>"Lien unique"</th>
                                <th>"Actions"</th>
                            </tr>
                        </thead>
                        <tbody>
                            <For
                                each=move || filtered_guests.get()
                                key=|g| (g.id, g.status.label_fr())
                                children=move |g| {
                                    let gid = g.id;
                                    let gname = g.name.clone();
                                    let gname_copy = g.name.clone();
                                    let base = public_app_url.get_untracked();
                                    let invite_link = format!("{base}/voeux/{}", g.slug);
                                    let link_copy = invite_link.clone();
                                    let wa_url = whatsapp_reminder_url(
                                        g.phone.as_deref(),
                                        &g.name,
                                        &invite_link,
                                        "Amir",
                                        "Leslie",
                                    );
                                    let badge_cls = match g.status {
                                        GuestStatus::Recorded => "badge badge-success",
                                        GuestStatus::Opened => "badge badge-gold",
                                        GuestStatus::LinkSent => "badge badge-new",
                                        GuestStatus::Invited => "badge",
                                    };
                                    let status_val = match g.status {
                                        GuestStatus::Invited => "invited",
                                        GuestStatus::LinkSent => "link_sent",
                                        GuestStatus::Opened => "opened",
                                        GuestStatus::Recorded => "recorded",
                                    };
                                    let can_remind = g.status != GuestStatus::Recorded;

                                    view! {
                                        <tr>
                                            <td>
                                                <div style="font-weight:600;">{g.name.clone()}</div>
                                            </td>
                                            <td style="font-size:0.9rem;color:var(--text-muted);">
                                                <div>{g.email.unwrap_or_else(|| "—".to_string())}</div>
                                                <div>{g.phone.unwrap_or_default()}</div>
                                            </td>
                                            <td>
                                                <select
                                                    class="select"
                                                    style="width:auto;min-height:40px;font-size:0.88rem;"
                                                    aria-label=format!("Statut de {}", gname)
                                                    prop:value=status_val
                                                    on:change=move |ev| {
                                                        let next = match event_target_value(&ev).as_str() {
                                                            "link_sent" => GuestStatus::LinkSent,
                                                            "opened" => GuestStatus::Opened,
                                                            "recorded" => GuestStatus::Recorded,
                                                            _ => GuestStatus::Invited,
                                                        };
                                                        spawn_local(async move {
                                                            if let Ok(updated) = api::patch_guest(
                                                                gid,
                                                                GuestPatchRequest {
                                                                    name: None,
                                                                    email: None,
                                                                    phone: None,
                                                                    status: Some(next),
                                                                },
                                                            )
                                                            .await
                                                            {
                                                                guests.update(|list| {
                                                                    if let Some(slot) = list.iter_mut().find(|x| x.id == updated.id) {
                                                                        *slot = updated;
                                                                    }
                                                                });
                                                            }
                                                        });
                                                    }
                                                >
                                                    <option value="invited">"Invité"</option>
                                                    <option value="link_sent">"Lien envoyé"</option>
                                                    <option value="opened">"A ouvert"</option>
                                                    <option value="recorded">"A enregistré"</option>
                                                </select>
                                            </td>
                                            <td>
                                                <span class=badge_cls style="margin-bottom:0.25rem;">{g.status.label_fr()}</span>
                                                <div style="font-size:0.82rem;color:var(--text-muted);max-width:220px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
                                                    {invite_link}
                                                </div>
                                            </td>
                                            <td>
                                                <div style="display:flex;flex-wrap:wrap;gap:0.45rem;">
                                                    <button
                                                        type="button"
                                                        class="btn btn-soft"
                                                        style="min-height:40px;padding:0.4rem 0.8rem;"
                                                        on:click=move |_| copy_link(link_copy.clone(), gname_copy.clone())
                                                    >
                                                        <IconCopy />
                                                        <span>"Copier le lien"</span>
                                                    </button>
                                                    <Show when=move || can_remind>
                                                        <a
                                                            href=wa_url.clone()
                                                            target="_blank"
                                                            rel="noopener noreferrer"
                                                            class="btn btn-outline"
                                                            style="min-height:40px;padding:0.4rem 0.8rem;"
                                                        >
                                                            "Relancer"
                                                        </a>
                                                    </Show>
                                                </div>
                                            </td>
                                        </tr>
                                    }
                                }
                            />
                        </tbody>
                    </table>
                </div>
            </Show>

            // Modale ajout invité (glass)
            <Show when=move || add_modal_open.get()>
                <div class="modal-backdrop" role="dialog" aria-modal="true" on:click=move |_| add_modal_open.set(false)>
                    <div class="modal-card glass-surface" on:click=move |ev| ev.stop_propagation()>
                        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:1rem;">
                            <h2>"Ajouter un invité"</h2>
                            <button type="button" class="icon-btn" on:click=move |_| add_modal_open.set(false) aria-label="Fermer">
                                <IconX />
                            </button>
                        </div>
                        <form on:submit=submit_add style="display:flex;flex-direction:column;gap:0.9rem;">
                            <div>
                                <label for="guest-name" style="display:block;font-weight:600;margin-bottom:0.35rem;">"Nom complet *"</label>
                                <input
                                    id="guest-name"
                                    type="text"
                                    class="input"
                                    required
                                    placeholder="ex. Clara & Maxime"
                                    prop:value=move || new_name.get()
                                    on:input=move |ev| new_name.set(event_target_value(&ev))
                                />
                            </div>
                            <div>
                                <label for="guest-email" style="display:block;font-weight:600;margin-bottom:0.35rem;">"Email (optionnel)"</label>
                                <input
                                    id="guest-email"
                                    type="email"
                                    class="input"
                                    placeholder="clara@exemple.fr"
                                    prop:value=move || new_email.get()
                                    on:input=move |ev| new_email.set(event_target_value(&ev))
                                />
                            </div>
                            <div>
                                <label for="guest-phone" style="display:block;font-weight:600;margin-bottom:0.35rem;">"Téléphone WhatsApp (optionnel)"</label>
                                <input
                                    id="guest-phone"
                                    type="tel"
                                    class="input"
                                    placeholder="+33612345678"
                                    prop:value=move || new_phone.get()
                                    on:input=move |ev| new_phone.set(event_target_value(&ev))
                                />
                            </div>
                            <div style="display:flex;justify-content:flex-end;gap:0.65rem;margin-top:0.5rem;">
                                <button type="button" class="btn btn-outline" on:click=move |_| add_modal_open.set(false)>"Annuler"</button>
                                <button type="submit" class="btn btn-primary" disabled=move || saving.get()>"Créer le lien unique"</button>
                            </div>
                        </form>
                    </div>
                </div>
            </Show>

            // Modale import CSV (glass)
            <Show when=move || import_modal_open.get()>
                <div class="modal-backdrop" role="dialog" aria-modal="true" on:click=move |_| import_modal_open.set(false)>
                    <div class="modal-card glass-surface" on:click=move |ev| ev.stop_propagation()>
                        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:1rem;">
                            <h2>"Importer une liste CSV"</h2>
                            <button type="button" class="icon-btn" on:click=move |_| import_modal_open.set(false) aria-label="Fermer">
                                <IconX />
                            </button>
                        </div>
                        <p style="color:var(--text-muted);margin-top:0;">
                            "Format : une ligne par invité avec "
                            <code>"Nom, Email, Téléphone"</code>
                            " (séparateur virgule ou point-virgule)."
                        </p>
                        <form on:submit=submit_import style="display:flex;flex-direction:column;gap:0.9rem;">
                            <input
                                type="file"
                                accept=".csv,text/csv"
                                on:change=move |ev| {
                                    if let Some(target) = ev.target()
                                        && let Ok(input) = target.dyn_into::<web_sys::HtmlInputElement>()
                                        && let Some(files) = input.files()
                                        && let Some(file) = files.get(0)
                                    {
                                        spawn_local(async move {
                                            if let Ok(text_js) = JsFuture::from(file.text()).await
                                                && let Some(text) = text_js.as_string()
                                            {
                                                csv_text.set(text);
                                            }
                                        });
                                    }
                                }
                            />
                            <textarea
                                class="textarea"
                                placeholder="Nom,Email,Téléphone&#10;Jeanne Martin,jeanne@exemple.fr,+33601020304"
                                prop:value=move || csv_text.get()
                                on:input=move |ev| csv_text.set(event_target_value(&ev))
                            ></textarea>
                            <div style="display:flex;justify-content:flex-end;gap:0.65rem;">
                                <button type="button" class="btn btn-outline" on:click=move |_| import_modal_open.set(false)>"Annuler"</button>
                                <button type="submit" class="btn btn-primary" disabled=move || saving.get()>"Importer"</button>
                            </div>
                        </form>
                    </div>
                </div>
            </Show>
        </AdminShell>
    }
}
