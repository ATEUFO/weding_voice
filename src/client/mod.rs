pub mod api;
pub mod components;
pub mod guest;
pub mod pages;
pub mod state;

use leptos::prelude::*;
use leptos_router::components::{Redirect, Route, Router, Routes};
use leptos_router::path;

use crate::client::components::ornament::PaperGrain;
use crate::client::guest::GuestPortalPage;
use crate::client::pages::dashboard::DashboardPage;
use crate::client::pages::guests::GuestsPage;
use crate::client::pages::login::LoginPage;
use crate::client::pages::messages::MessagesPage;
use crate::client::pages::qr::QrPage;
use crate::client::pages::settings::SettingsPage;
use crate::client::pages::trash::TrashPage;
use crate::client::state::player::PlayerState;
use crate::client::state::theme::ThemeState;
use crate::client::state::toast::ToastState;

#[component]
pub fn App() -> impl IntoView {
    let theme = ThemeState::init();
    let toast = ToastState::new();
    let player = PlayerState::new();

    provide_context(theme);
    provide_context(toast);
    provide_context(player);

    view! {
        <PaperGrain />
        <Router>
            <Routes fallback=|| view! { <GuestPortalPage /> }>
                <Route path=path!("/") view=GuestPortalPage />
                <Route path=path!("/voeux") view=GuestPortalPage />
                <Route path=path!("/voeux/:slug") view=GuestPortalPage />
                <Route path=path!("/qr") view=QrPage />
                <Route path=path!("/admin/login") view=LoginPage />
                <Route path=path!("/admin") view=DashboardPage />
                <Route path=path!("/admin/messages") view=MessagesPage />
                <Route path=path!("/admin/invites") view=GuestsPage />
                <Route path=path!("/admin/corbeille") view=TrashPage />
                <Route path=path!("/admin/parametres") view=SettingsPage />
                <Route path=path!("/admin/*any") view=|| view! { <Redirect path="/admin" /> } />
            </Routes>
        </Router>
    }
}
