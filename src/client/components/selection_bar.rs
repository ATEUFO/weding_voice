use leptos::prelude::*;

use crate::client::components::icons::{IconDownload, IconHeart, IconTag, IconTrash, IconX};

#[component]
pub fn SelectionBar(
    selected_count: Signal<usize>,
    on_download_zip: Callback<()>,
    on_favorite_all: Callback<()>,
    on_add_tag: Callback<String>,
    on_trash_all: Callback<()>,
    on_clear: Callback<()>,
) -> impl IntoView {
    let tag_prompt_open = RwSignal::new(false);
    let tag_input = RwSignal::new(String::new());

    let submit_tag = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let val = tag_input.get_untracked().trim().to_string();
        if !val.is_empty() {
            on_add_tag.run(val);
            tag_input.set(String::new());
            tag_prompt_open.set(false);
        }
    };

    view! {
        <Show when=move || { selected_count.get() > 0 }>
            <div class="selection-bar glass-surface" role="region" aria-label="Actions sur la sélection">
                <span style="font-weight:600;padding:0 0.35rem;">
                    {move || {
                        let c = selected_count.get();
                        if c == 1 { "1 sélectionné".to_string() } else { format!("{c} sélectionnés") }
                    }}
                </span>

                <button type="button" class="btn btn-primary" on:click=move |_| on_download_zip.run(())>
                    <IconDownload />
                    <span>"Télécharger la sélection (ZIP)"</span>
                </button>

                <button type="button" class="btn btn-soft" on:click=move |_| on_favorite_all.run(())>
                    <IconHeart filled=true />
                    <span>"Favoris"</span>
                </button>

                <Show
                    when=move || tag_prompt_open.get()
                    fallback=move || view! {
                        <button type="button" class="btn btn-soft" on:click=move |_| tag_prompt_open.set(true)>
                            <IconTag />
                            <span>"Ajouter un tag"</span>
                        </button>
                    }
                >
                    <form on:submit=submit_tag style="display:flex;align-items:center;gap:0.4rem;">
                        <input
                            type="text"
                            class="input"
                            style="width:150px;min-height:40px;"
                            placeholder="ex. famille"
                            prop:value=move || tag_input.get()
                            on:input=move |ev| tag_input.set(event_target_value(&ev))
                        />
                        <button type="submit" class="btn btn-primary" style="min-height:40px;">"OK"</button>
                        <button type="button" class="icon-btn" on:click=move |_| tag_prompt_open.set(false) aria-label="Annuler">
                            <IconX />
                        </button>
                    </form>
                </Show>

                <button type="button" class="btn btn-outline" style="color:var(--danger);border-color:rgba(181,82,74,0.4);" on:click=move |_| on_trash_all.run(())>
                    <IconTrash />
                    <span>"Corbeille"</span>
                </button>

                <button type="button" class="icon-btn" on:click=move |_| on_clear.run(()) aria-label="Tout désélectionner">
                    <IconX />
                </button>
            </div>
        </Show>
    }
}
