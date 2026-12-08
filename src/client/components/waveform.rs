use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;

use crate::client::state::player::PlayerState;

#[component]
pub fn MiniWaveform(peaks: Option<Vec<f32>>) -> impl IntoView {
    let bars: Vec<u32> = match peaks {
        Some(list) if !list.is_empty() => {
            let step = (list.len() as f32 / 24.0).max(1.0);
            (0..24)
                .map(|i| {
                    let idx = ((i as f32 * step) as usize).min(list.len() - 1);
                    let h = (list[idx].clamp(0.18, 1.0) * 26.0).round() as u32;
                    h.max(5)
                })
                .collect()
        }
        _ => (0..24)
            .map(|i| {
                let v = ((i as f32 * 0.65).sin().abs() * 18.0 + 7.0).round() as u32;
                v.clamp(5, 26)
            })
            .collect(),
    };

    view! {
        <div class="mini-wave" aria-hidden="true">
            {bars.into_iter().map(|h| {
                let style = format!("height: {h}px;");
                view! { <span class="mini-wave-bar" style=style></span> }
            }).collect_view()}
        </div>
    }
}

#[component]
pub fn WaveSurferDock(player: PlayerState) -> impl IntoView {
    let ws_ready = RwSignal::new(false);

    Effect::new(move |_| {
        let url = player.current_url.get();
        let msg = player.current_message();

        let Some(u) = url else {
            ws_ready.set(false);
            destroy_ws();
            return;
        };
        let Some(m) = msg else {
            ws_ready.set(false);
            return;
        };
        if m.media_type != crate::shared::models::MediaType::Audio || u.is_empty() {
            ws_ready.set(false);
            destroy_ws();
            return;
        }

        let peaks = m.waveform_peaks.clone();
        spawn_local(async move {
            let ok = mount_ws("ws-player-container", "global-audio-el", peaks).await;
            ws_ready.set(ok);
        });
    });

    view! {
        <div style="width:100%;">
            <div
                id="ws-player-container"
                class="player-wave-host"
                style=move || if ws_ready.get() { "display:block;" } else { "display:none;" }
                aria-label="Onde sonore cliquable"
            ></div>
            <Show when=move || !ws_ready.get()>
                <input
                    type="range"
                    class="player-range-fallback"
                    min="0"
                    max=move || format!("{:.1}", player.duration.get().max(1.0))
                    step="0.5"
                    prop:value=move || format!("{:.1}", player.current_time.get())
                    on:input=move |ev| {
                        if let Ok(val) = event_target_value(&ev).parse::<f64>() {
                            player.seek_to(val);
                        }
                    }
                    aria-label="Position de lecture"
                />
            </Show>
        </div>
    }
}

async fn mount_ws(container_id: &str, audio_id: &str, peaks: Option<Vec<f32>>) -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    let Ok(bridge) = js_sys::Reflect::get(&win, &JsValue::from_str("__weddingWaveSurfer")) else {
        return false;
    };
    if bridge.is_undefined() {
        return false;
    }
    let Ok(mount_fn_val) = js_sys::Reflect::get(&bridge, &JsValue::from_str("mount")) else {
        return false;
    };
    let Ok(mount_fn) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(mount_fn_val) else {
        return false;
    };

    let peaks_js = match peaks {
        Some(p) => {
            let arr = js_sys::Array::new();
            for v in p {
                arr.push(&JsValue::from_f64(v as f64));
            }
            arr.into()
        }
        None => JsValue::NULL,
    };

    let Ok(res) = mount_fn.call3(
        &bridge,
        &JsValue::from_str(container_id),
        &JsValue::from_str(audio_id),
        &peaks_js,
    ) else {
        return false;
    };

    let Ok(promise) = wasm_bindgen::JsCast::dyn_into::<js_sys::Promise>(res) else {
        return false;
    };
    JsFuture::from(promise)
        .await
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn destroy_ws() {
    if let Some(win) = web_sys::window()
        && let Ok(bridge) = js_sys::Reflect::get(&win, &JsValue::from_str("__weddingWaveSurfer"))
        && !bridge.is_undefined()
        && let Ok(fn_val) = js_sys::Reflect::get(&bridge, &JsValue::from_str("destroy"))
        && let Ok(func) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(fn_val)
    {
        let _ = func.call0(&bridge);
    }
}
