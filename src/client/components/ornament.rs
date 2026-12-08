use leptos::prelude::*;

/// Séparateur décoratif discret (deux alliances entrelacées & feuillage minimaliste)
#[component]
pub fn OrnamentDivider() -> impl IntoView {
    view! {
        <div class="ornament-divider" aria-hidden="true">
            <span class="ornament-line"></span>
            <svg width="46" height="22" viewBox="0 0 46 22" fill="none" stroke="currentColor" stroke-width="1.25">
                <circle cx="19" cy="11" r="6.5" opacity="0.85"/>
                <circle cx="27" cy="11" r="6.5" opacity="0.85"/>
                <path d="M3 11 C7 8, 9 11, 11 11" stroke-linecap="round" opacity="0.65"/>
                <path d="M43 11 C39 8, 37 11, 35 11" stroke-linecap="round" opacity="0.65"/>
            </svg>
            <span class="ornament-line"></span>
        </div>
    }
}

#[component]
pub fn PaperGrain() -> impl IntoView {
    view! { <div class="paper-grain" aria-hidden="true"></div> }
}
