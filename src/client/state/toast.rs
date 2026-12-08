use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;

#[derive(Debug, Clone)]
pub struct ToastItem {
    pub id: u64,
    pub message: String,
    pub is_error: bool,
}

#[derive(Clone, Copy)]
pub struct ToastState {
    pub items: RwSignal<Vec<ToastItem>>,
    next_id: RwSignal<u64>,
}

impl ToastState {
    pub fn new() -> Self {
        Self {
            items: RwSignal::new(Vec::new()),
            next_id: RwSignal::new(1),
        }
    }

    pub fn push_ok(&self, message: impl Into<String>) {
        self.push(message.into(), false);
    }

    pub fn push_err(&self, message: impl Into<String>) {
        self.push(message.into(), true);
    }

    fn push(&self, message: String, is_error: bool) {
        let id = self.next_id.get_untracked();
        self.next_id.set(id + 1);

        self.items.update(|list| {
            list.push(ToastItem {
                id,
                message,
                is_error,
            });
        });

        let items = self.items;
        spawn_local(async move {
            TimeoutFuture::new(4200).await;
            items.update(|list| list.retain(|t| t.id != id));
        });
    }

    pub fn dismiss(&self, id: u64) {
        self.items.update(|list| list.retain(|t| t.id != id));
    }
}

impl Default for ToastState {
    fn default() -> Self {
        Self::new()
    }
}
