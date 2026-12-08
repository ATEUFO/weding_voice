use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::client::api;
use crate::client::components::ornament::OrnamentDivider;
use crate::client::components::pin_pad::PinPad;
use crate::shared::format::format_duration_hms;
use crate::shared::models::LoginRequest;

#[component]
pub fn LoginPage() -> impl IntoView {
    let pin = RwSignal::new(String::new());
    let remember_me = RwSignal::new(true);
    let loading = RwSignal::new(false);
    let shaking = RwSignal::new(false);
    let error_msg = RwSignal::new(Option::<String>::None);
    let lockout_seconds = RwSignal::new(0i64);

    let is_locked = Signal::derive(move || loading.get() || lockout_seconds.get() > 0);

    // Décompte chaque seconde pendant un blocage temporaire
    Effect::new(move |_| {
        if lockout_seconds.get() > 0 {
            spawn_local(async move {
                TimeoutFuture::new(1000).await;
                lockout_seconds.update(|s| {
                    if *s > 0 {
                        *s -= 1;
                    }
                });
            });
        }
    });

    let submit_pin = Callback::new(move |code: String| {
        if loading.get_untracked() || lockout_seconds.get_untracked() > 0 {
            return;
        }
        loading.set(true);
        error_msg.set(None);
        let remember = remember_me.get_untracked();

        spawn_local(async move {
            match api::login(LoginRequest {
                pin: code,
                remember_me: remember,
            })
            .await
            {
                Ok(_) => {
                    if let Some(win) = web_sys::window() {
                        let _ = win.location().set_href("/admin");
                    }
                }
                Err(err) => {
                    loading.set(false);
                    pin.set(String::new());
                    shaking.set(true);
                    error_msg.set(Some(err.message));
                    if let Some(retry) = err.retry_after_seconds
                        && retry > 0
                    {
                        lockout_seconds.set(retry);
                    }
                }
            }
        });
    });

    view! {
        <main class="login-page">
            <section class="login-card glass-surface" aria-label="Connexion à l'espace des mariés">
                <h1 class="couple-script login-couple">"Amir & Leslie"</h1>
                <p class="login-subtitle">"Vos proches ont des choses à vous dire"</p>

                <OrnamentDivider />

                <p style="margin:0;font-size:0.95rem;color:var(--text-muted);">
                    "Entrez votre code à 6 chiffres"
                </p>

                <PinPad
                    pin=pin
                    disabled=is_locked
                    shaking=shaking
                    on_complete=submit_pin
                />

                <Show when=move || { lockout_seconds.get() > 0 }>
                    <div class="pin-error-box" role="alert">
                        <div style="font-weight:600;">
                            {move || error_msg.get().unwrap_or_else(|| "Trop de tentatives.".to_string())}
                        </div>
                        <div style="margin-top:0.25rem;">
                            "Nouvelle tentative possible dans "
                            <strong>{move || format_duration_hms(lockout_seconds.get())}</strong>
                        </div>
                    </div>
                </Show>

                <Show when=move || { lockout_seconds.get() == 0 && error_msg.get().is_some() }>
                    <div class="pin-error-box" role="alert">
                        {move || error_msg.get().unwrap_or_default()}
                    </div>
                </Show>

                <div style="margin-top:0.5rem;">
                    <label class="remember-row">
                        <input
                            type="checkbox"
                            class="checkbox-touch"
                            prop:checked=move || remember_me.get()
                            on:change=move |ev| remember_me.set(event_target_checked(&ev))
                        />
                        <span>"Rester connecté (7 jours)"</span>
                    </label>
                </div>

                <Show when=move || loading.get()>
                    <p style="margin:0.5rem 0 0;color:var(--text-muted);font-size:0.9rem;">
                        "Ouverture du carnet..."
                    </p>
                </Show>
            </section>
        </main>
    }
}
