use leptos::prelude::*;

#[component]
pub fn DashboardSkeleton() -> impl IntoView {
    view! {
        <div aria-busy="true" aria-label="Chargement du tableau de bord">
            <div class="stats-grid" style="margin-bottom: 1.5rem;">
                {(0..5).map(|_| view! {
                    <div class="stat-card">
                        <div class="skeleton-block" style="height: 16px; width: 55%;"></div>
                        <div class="skeleton-block" style="height: 40px; width: 45%; margin: 0.4rem 0;"></div>
                        <div class="skeleton-block" style="height: 14px; width: 70%;"></div>
                    </div>
                }).collect_view()}
            </div>
            <div class="surface-card">
                <div class="skeleton-block" style="height: 22px; width: 35%; margin-bottom: 1rem;"></div>
                <div class="skeleton-block" style="height: 14px; width: 100%; margin-bottom: 1.25rem;"></div>
                <div class="skeleton-block" style="height: 64px; width: 100%; margin-bottom: 0.75rem;"></div>
                <div class="skeleton-block" style="height: 64px; width: 100%;"></div>
            </div>
        </div>
    }
}

#[component]
pub fn MessagesSkeleton() -> impl IntoView {
    view! {
        <div class="messages-list" aria-busy="true" aria-label="Chargement des vœux">
            {(0..6).map(|_| view! {
                <div class="message-card">
                    <div style="display:flex;align-items:center;gap:1rem;">
                        <div class="skeleton-block" style="width:44px;height:44px;border-radius:50%;"></div>
                        <div style="flex:1;display:flex;flex-direction:column;gap:0.45rem;">
                            <div class="skeleton-block" style="height:18px;width:32%;"></div>
                            <div class="skeleton-block" style="height:14px;width:54%;"></div>
                        </div>
                        <div class="skeleton-block" style="height:36px;width:96px;border-radius:999px;"></div>
                    </div>
                </div>
            }).collect_view()}
        </div>
    }
}
