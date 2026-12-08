use chrono::Utc;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_location;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

use crate::client::api;
use crate::client::components::icons::{
    IconHome, IconLogOut, IconMail, IconMoon, IconQrCode, IconSettings, IconSun, IconTrash,
    IconUsers, IconX,
};
use crate::client::components::player_bar::PlayerDock;
use crate::client::state::player::PlayerState;
use crate::client::state::theme::ThemeState;
use crate::client::state::toast::ToastState;
use crate::shared::format::wedding_countdown_fr;
use crate::shared::models::{MessagePatchRequest, WeddingConfig};

#[component]
pub fn ToastStack(toast: ToastState) -> impl IntoView {
    view! {
        <div class="toast-stack" role="status" aria-live="polite">
            <For
                each=move || toast.items.get()
                key=|item| item.id
                children=move |item| {
                    let cls = if item.is_error { "toast-item is-error" } else { "toast-item" };
                    let id = item.id;
                    view! {
                        <div class=cls>
                            <span>{item.message}</span>
                            <button
                                type="button"
                                class="btn-ghost"
                                style="min-width:36px;min-height:36px;padding:0;border-radius:50%;display:inline-flex;align-items:center;justify-content:center;border:none;cursor:pointer;"
                                on:click=move |_| toast.dismiss(id)
                                aria-label="Fermer la notification"
                            >
                                <IconX />
                            </button>
                        </div>
                    }
                }
            />
        </div>
    }
}

#[component]
pub fn AdminShell(children: Children) -> impl IntoView {
    let theme = expect_context::<ThemeState>();
    let toast = expect_context::<ToastState>();
    let player = expect_context::<PlayerState>();
    let location = use_location();

    let config = RwSignal::new(Option::<WeddingConfig>::None);

    Effect::new(move |_| {
        spawn_local(async move {
            if let Ok(cfg) = api::get_config().await {
                config.set(Some(cfg));
            }
        });
    });

    // Raccourcis clavier globaux (Espace, Flèches, F, D)
    Effect::new(move |_| {
        let Some(win) = web_sys::window() else {
            return;
        };
        let handler = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
            move |ev: web_sys::KeyboardEvent| {
                if ev.ctrl_key() || ev.meta_key() || ev.alt_key() {
                    return;
                }
                if let Some(doc) = web_sys::window().and_then(|w| w.document())
                    && let Some(active) = doc.active_element()
                {
                    let tag = active.tag_name().to_ascii_uppercase();
                    if tag == "INPUT" || tag == "TEXTAREA" || tag == "SELECT" {
                        return;
                    }
                }

                let key = ev.key();
                if key == " " {
                    if player.current_message().is_some() {
                        ev.prevent_default();
                        player.toggle_play_pause();
                    }
                } else if key == "ArrowLeft" {
                    if player.current_message().is_some() {
                        ev.prevent_default();
                        player.play_prev(toast);
                    }
                } else if key == "ArrowRight" {
                    if player.current_message().is_some() {
                        ev.prevent_default();
                        player.play_next(toast);
                    }
                } else if key == "f" || key == "F" {
                    if let Some(msg) = player.current_message() {
                        ev.prevent_default();
                        let next_fav = !msg.is_favorite;
                        spawn_local(async move {
                            if let Ok(updated) = api::patch_message(
                                msg.id,
                                MessagePatchRequest {
                                    is_favorite: Some(next_fav),
                                    tags: None,
                                    private_note: None,
                                    listened: None,
                                    status: None,
                                },
                            )
                            .await
                            {
                                player.apply_message_update(updated);
                                toast.push_ok(if next_fav {
                                    "Ajouté aux favoris ♥"
                                } else {
                                    "Retiré des favoris"
                                });
                            }
                        });
                    }
                } else if (key == "d" || key == "D")
                    && let Some(msg) = player.current_message()
                {
                    ev.prevent_default();
                    api::trigger_single_download(msg.id);
                }
            },
        );
        let target: &web_sys::EventTarget = win.as_ref();
        let _ = target.add_event_listener_with_callback(
            "keydown",
            handler.as_ref().unchecked_ref(),
        );
        let js_cb = handler.into_js_value();
        on_cleanup(move || {
            if let Some(w) = web_sys::window() {
                let t: &web_sys::EventTarget = w.as_ref();
                let _ = t.remove_event_listener_with_callback("keydown", js_cb.unchecked_ref());
            }
        });
    });

    let couple_label = move || {
        config
            .get()
            .map(|c| format!("{} & {}", c.partner_one, c.partner_two))
            .unwrap_or_else(|| "Amir & Leslie".to_string())
    };

    let countdown_label = move || {
        config
            .get()
            .map(|c| wedding_countdown_fr(c.wedding_date, Utc::now()))
            .unwrap_or_else(|| "Carnet de mariage".to_string())
    };

    let do_logout = move |_| {
        spawn_local(async move {
            let _ = api::logout().await;
            if let Some(win) = web_sys::window() {
                let _ = win.location().set_href("/admin/login");
            }
        });
    };

    let is_active = move |target: &'static str| {
        let p = location.pathname.get();
        if target == "/admin" {
            p == "/admin" || p == "/admin/"
        } else {
            p.starts_with(target)
        }
    };

    view! {
        <div class="admin-shell">
            <aside class="sidebar" aria-label="Navigation principale">
                <div>
                    <div class="sidebar-brand">
                        <span class="couple-script">{couple_label}</span>
                        <span class="sidebar-countdown">{countdown_label}</span>
                    </div>

                    <nav class="sidebar-nav" style="margin-top:1.25rem;">
                        <A href="/admin" attr:class=move || if is_active("/admin") { "nav-link is-active" } else { "nav-link" }>
                            <IconHome />
                            <span>"Tableau de bord"</span>
                        </A>
                        <A href="/admin/messages" attr:class=move || if is_active("/admin/messages") { "nav-link is-active" } else { "nav-link" }>
                            <IconMail />
                            <span>"Vœux reçus"</span>
                        </A>
                        <A href="/admin/invites" attr:class=move || if is_active("/admin/invites") { "nav-link is-active" } else { "nav-link" }>
                            <IconUsers />
                            <span>"Invités"</span>
                        </A>
                        <A href="/qr" attr:class=move || if is_active("/qr") { "nav-link is-active" } else { "nav-link" }>
                            <IconQrCode />
                            <span>"QR & Partage"</span>
                        </A>
                        <A href="/admin/corbeille" attr:class=move || if is_active("/admin/corbeille") { "nav-link is-active" } else { "nav-link" }>
                            <IconTrash />
                            <span>"Corbeille"</span>
                        </A>
                        <A href="/admin/parametres" attr:class=move || if is_active("/admin/parametres") { "nav-link is-active" } else { "nav-link" }>
                            <IconSettings />
                            <span>"Paramètres"</span>
                        </A>
                    </nav>
                </div>

                <div class="sidebar-footer">
                    <button
                        type="button"
                        class="btn btn-soft"
                        style="width:100%;justify-content:flex-start;"
                        on:click=move |_| theme.toggle_light_dark()
                        aria-label="Basculer le mode clair ou sombre"
                    >
                        {move || {
                            let _ = theme.mode.get();
                            if theme.resolved_theme() == "dark" {
                                view! { <IconSun /> <span>"Mode clair"</span> }.into_any()
                            } else {
                                view! { <IconMoon /> <span>"Mode sombre"</span> }.into_any()
                            }
                        }}
                    </button>

                    <button
                        type="button"
                        class="btn btn-outline"
                        style="width:100%;justify-content:flex-start;"
                        on:click=do_logout
                    >
                        <IconLogOut />
                        <span>"Se déconnecter"</span>
                    </button>
                </div>
            </aside>

            <div class="main-column">
                <header class="topbar">
                    <div class="topbar-mobile-brand">
                        <span class="couple-script">{couple_label}</span>
                        <span class="badge">{countdown_label}</span>
                    </div>

                    <div class="topbar-actions">
                        <button
                            type="button"
                            class="icon-btn"
                            on:click=move |_| theme.toggle_light_dark()
                            aria-label="Basculer clair / sombre"
                            title="Basculer clair / sombre"
                        >
                            {move || {
                                let _ = theme.mode.get();
                                if theme.resolved_theme() == "dark" {
                                    view! { <IconSun /> }.into_any()
                                } else {
                                    view! { <IconMoon /> }.into_any()
                                }
                            }}
                        </button>
                        <button
                            type="button"
                            class="btn btn-outline"
                            on:click=do_logout
                        >
                            <IconLogOut />
                            <span>"Se déconnecter"</span>
                        </button>
                    </div>
                </header>

                <main class="page-content">
                    {children()}
                </main>
            </div>

            <nav class="mobile-bottom-nav" aria-label="Navigation mobile">
                <A href="/admin" attr:class=move || if is_active("/admin") { "mobile-nav-item is-active" } else { "mobile-nav-item" }>
                    <IconHome />
                    <span>"Accueil"</span>
                </A>
                <A href="/admin/messages" attr:class=move || if is_active("/admin/messages") { "mobile-nav-item is-active" } else { "mobile-nav-item" }>
                    <IconMail />
                    <span>"Vœux"</span>
                </A>
                <A href="/admin/invites" attr:class=move || if is_active("/admin/invites") { "mobile-nav-item is-active" } else { "mobile-nav-item" }>
                    <IconUsers />
                    <span>"Invités"</span>
                </A>
                <A href="/admin/corbeille" attr:class=move || if is_active("/admin/corbeille") { "mobile-nav-item is-active" } else { "mobile-nav-item" }>
                    <IconTrash />
                    <span>"Corbeille"</span>
                </A>
                <A href="/admin/parametres" attr:class=move || if is_active("/admin/parametres") { "mobile-nav-item is-active" } else { "mobile-nav-item" }>
                    <IconSettings />
                    <span>"Réglages"</span>
                </A>
            </nav>

            <PlayerDock player=player toast=toast />
            <ToastStack toast=toast />
        </div>
    }
}
