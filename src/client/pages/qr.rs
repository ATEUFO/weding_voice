use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen_futures::JsFuture;

use crate::client::api;
use crate::client::components::icons::{IconCopy, IconDownload};
use crate::client::components::ornament::OrnamentDivider;
use crate::client::components::shell::AdminShell;
use crate::client::state::toast::ToastState;

#[component]
pub fn QrPage() -> impl IntoView {
    let toast = expect_context::<ToastState>();

    let couple = RwSignal::new("Amir & Leslie".to_string());
    let public_url = RwSignal::new(String::new());
    let link_opens = RwSignal::new(0i64);

    Effect::new(move |_| {
        spawn_local(async move {
            let origin = web_sys::window()
                .and_then(|w| w.location().origin().ok())
                .unwrap_or_else(|| "http://127.0.0.1:3000".to_string());
            if let Ok(cfg) = api::get_config().await {
                couple.set(format!("{} & {}", cfg.partner_one, cfg.partner_two));
                public_url.set(format!("{origin}/{}", cfg.public_slug));
                link_opens.set(cfg.link_opens_count);
            } else {
                public_url.set(format!("{origin}/amir-et-leslie"));
            }
        });
    });

    let copy_public_link = move |_| {
        let link = public_url.get_untracked();
        spawn_local(async move {
            if let Some(win) = web_sys::window() {
                let promise = win.navigator().clipboard().write_text(&link);
                if JsFuture::from(promise).await.is_ok() {
                    toast.push_ok("Lien public copié dans le presse-papier !");
                    return;
                }
            }
            toast.push_err("Copie refusée par le navigateur.");
        });
    };

    let whatsapp_template = move || {
        let link = public_url.get();
        let c = couple.get();
        format!(
            "Coucou ! Pour le mariage de {c}, nous préparons un joli carnet de souvenirs avec vos voix et vidéos. En 2 minutes depuis votre téléphone, laissez-leur un petit mot ici : {link} 💌"
        )
    };

    let copy_wa_message = move |_| {
        let text = whatsapp_template();
        spawn_local(async move {
            if let Some(win) = web_sys::window() {
                let promise = win.navigator().clipboard().write_text(&text);
                if JsFuture::from(promise).await.is_ok() {
                    toast.push_ok("Message WhatsApp prêt à coller !");
                }
            }
        });
    };

    let print_card = move |_| {
        if let Some(win) = web_sys::window() {
            let _ = win.print();
        }
    };

    view! {
        <AdminShell>
            <div class="page-header no-print">
                <div>
                    <h1>"QR Code & Partage invités"</h1>
                    <p class="page-subtitle">
                        "Un lien unique à partager par WhatsApp, SMS, mail ou à imprimer sur vos faire-part."
                    </p>
                </div>

                <div style="display:flex;flex-wrap:wrap;gap:0.65rem;">
                    <a href="/api/admin/qr.png?download=1" download="Amir-Leslie_QR_Voeux.png" class="btn btn-primary">
                        <IconDownload />
                        <span>"Télécharger PNG HD"</span>
                    </a>
                    <a href="/api/admin/qr.svg?download=1" download="Amir-Leslie_QR_Voeux.svg" class="btn btn-soft">
                        <IconDownload />
                        <span>"Télécharger SVG"</span>
                    </a>
                    <button type="button" class="btn btn-outline" on:click=print_card>
                        <span>"Imprimer le carton"</span>
                    </button>
                </div>
            </div>

            <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(300px,1fr));gap:1.5rem;align-items:start;">
                // Carte imprimable prête pour les faire-part / tables
                <section class="qr-print-card" aria-label="Carton QR code imprimable">
                    <div class="qr-print-inner">
                        <div class="couple-script" style="font-size:2.85rem;color:#2B2420;">
                            {couple}
                        </div>
                        <p style="font-family:var(--font-serif);font-size:1.35rem;margin:0.35rem 0 0.75rem;color:#2B2420;">
                            "Laissez-nous un message de votre voix"
                        </p>
                        <OrnamentDivider />
                        <img
                            src="/api/admin/qr.svg"
                            alt="QR Code du carnet de vœux"
                            style="width:240px;height:240px;margin:0.5rem auto;display:block;border-radius:12px;"
                        />
                        <p style="font-size:0.9rem;color:#6C5E54;margin:0.75rem 0 0;">
                            "Scannez avec votre appareil photo · Sans inscription"
                        </p>
                        <p style="font-size:0.82rem;color:#8E5042;margin:0.25rem 0 0;word-break:break-all;">
                            {public_url}
                        </p>
                    </div>
                </section>

                // Panneau lien rapide + message WhatsApp pré-rédigé
                <section class="surface-card no-print" style="display:flex;flex-direction:column;gap:1.15rem;">
                    <div>
                        <h2>"Lien unique pour tous vos invités"</h2>
                        <p style="color:var(--text-muted);margin:0.35rem 0 0;">
                            {move || format!("Ce lien a déjà été ouvert {} fois.", link_opens.get())}
                        </p>
                    </div>

                    <div style="display:flex;gap:0.6rem;flex-wrap:wrap;">
                        <input
                            type="text"
                            readonly
                            class="input"
                            style="flex:1 1 220px;"
                            prop:value=move || public_url.get()
                            aria-label="Lien public d'invitation"
                        />
                        <button type="button" class="btn btn-primary" on:click=copy_public_link>
                            <IconCopy />
                            <span>"Copier le lien"</span>
                        </button>
                    </div>

                    <div>
                        <div style="font-weight:600;margin-bottom:0.4rem;">"Message WhatsApp / SMS pré-rédigé"</div>
                        <textarea
                            readonly
                            class="textarea"
                            style="min-height:110px;background:var(--surface-soft);"
                            prop:value=whatsapp_template
                        ></textarea>
                        <button type="button" class="btn btn-soft" style="margin-top:0.6rem;" on:click=copy_wa_message>
                            <IconCopy />
                            <span>"Copier le message complet"</span>
                        </button>
                    </div>
                </section>
            </div>
        </AdminShell>
    }
}
