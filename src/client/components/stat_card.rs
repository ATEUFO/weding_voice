use leptos::prelude::*;

#[component]
pub fn StatCard(
    label: &'static str,
    value: String,
    hint: String,
    #[prop(optional)] accent: bool,
) -> impl IntoView {
    let style = if accent {
        "border-color: var(--border-accent);"
    } else {
        ""
    };
    view! {
        <article class="stat-card" style=style>
            <div class="stat-card-head">
                <span>{label}</span>
            </div>
            <div class="stat-card-value">{value}</div>
            <div class="stat-card-hint">{hint}</div>
        </article>
    }
}
