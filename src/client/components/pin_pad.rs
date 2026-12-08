use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

#[component]
pub fn PinPad(
    pin: RwSignal<String>,
    disabled: Signal<bool>,
    shaking: RwSignal<bool>,
    on_complete: Callback<String>,
) -> impl IntoView {
    let push_digit = move |digit: char| {
        if disabled.get_untracked() {
            return;
        }
        let mut cur = pin.get_untracked();
        if cur.len() < 6 {
            cur.push(digit);
            let len = cur.len();
            pin.set(cur.clone());
            if len == 6 {
                on_complete.run(cur);
            }
        }
    };

    let pop_digit = move |_| {
        if disabled.get_untracked() {
            return;
        }
        pin.update(|p| {
            p.pop();
        });
    };

    let clear_pin = move |_| {
        if disabled.get_untracked() {
            return;
        }
        pin.set(String::new());
    };

    // Saisie au clavier physique
    Effect::new(move |_| {
        let Some(win) = web_sys::window() else {
            return;
        };
        let handler = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
            move |ev: web_sys::KeyboardEvent| {
                if ev.ctrl_key() || ev.meta_key() || ev.alt_key() {
                    return;
                }
                let key = ev.key();
                if key.len() == 1
                    && let Some(ch) = key.chars().next()
                    && ch.is_ascii_digit()
                {
                    ev.prevent_default();
                    push_digit(ch);
                } else if key == "Backspace" {
                    ev.prevent_default();
                    if !disabled.get_untracked() {
                        pin.update(|p| {
                            p.pop();
                        });
                    }
                } else if key == "Escape" {
                    if !disabled.get_untracked() {
                        pin.set(String::new());
                    }
                }
            },
        );
        let target: &web_sys::EventTarget = win.as_ref();
        let _ = target.add_event_listener_with_callback(
            "keydown",
            handler.as_ref().unchecked_ref(),
        );
        // Garde la closure vivante jusqu'à démontage via on_cleanup
        let js_cb = handler.into_js_value();
        on_cleanup(move || {
            if let Some(w) = web_sys::window() {
                let t: &web_sys::EventTarget = w.as_ref();
                let _ = t.remove_event_listener_with_callback("keydown", js_cb.unchecked_ref());
            }
        });
    });

    // Arrête la classe de secousse après l'animation
    Effect::new(move |_| {
        if shaking.get() {
            spawn_local(async move {
                TimeoutFuture::new(460).await;
                shaking.set(false);
            });
        }
    });

    let digits_top = ['1', '2', '3', '4', '5', '6', '7', '8', '9'];

    view! {
        <div>
            <div
                class=move || if shaking.get() { "pin-dots is-shaking" } else { "pin-dots" }
                role="status"
                aria-label=move || format!("{} chiffres saisis sur 6", pin.get().len())
            >
                {(0..6).map(|idx| {
                    view! {
                        <span class={move || if pin.get().len() > idx { "pin-dot is-filled" } else { "pin-dot" }}></span>
                    }
                }).collect_view()}
            </div>

            <div class="pin-pad-grid" role="group" aria-label="Clavier numérique du code PIN">
                {digits_top.into_iter().map(|d| {
                    let label = format!("Chiffre {d}");
                    view! {
                        <button
                            type="button"
                            class="pin-key"
                            disabled=move || disabled.get()
                            aria-label=label
                            on:click=move |_| push_digit(d)
                        >
                            {d.to_string()}
                        </button>
                    }
                }).collect_view()}

                <button
                    type="button"
                    class="pin-key pin-key-action"
                    disabled=move || disabled.get()
                    aria-label="Effacer tout le code"
                    on:click=clear_pin
                >
                    "Effacer"
                </button>
                <button
                    type="button"
                    class="pin-key"
                    disabled=move || disabled.get()
                    aria-label="Chiffre 0"
                    on:click=move |_| push_digit('0')
                >
                    "0"
                </button>
                <button
                    type="button"
                    class="pin-key pin-key-action"
                    disabled=move || disabled.get()
                    aria-label="Supprimer le dernier chiffre"
                    on:click=pop_digit
                >
                    "⌫"
                </button>
            </div>
        </div>
    }
}
