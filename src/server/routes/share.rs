use std::sync::OnceLock;

use axum::extract::{Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use qrcode::render::svg;
use qrcode::{EcLevel, QrCode};
use serde::Deserialize;

use crate::server::routes::AppState;
use crate::server::store::AppError;

static OG_PNG_CACHE: OnceLock<Vec<u8>> = OnceLock::new();
static ICON_192_CACHE: OnceLock<Vec<u8>> = OnceLock::new();
static ICON_512_CACHE: OnceLock<Vec<u8>> = OnceLock::new();

#[derive(Debug, Deserialize)]
pub struct QrQuery {
    pub download: Option<u8>,
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub async fn serve_public_spa(State(state): State<AppState>) -> Result<Response, AppError> {
    let index_path = state.config.dist_dir.join("index.html");
    let raw_html = tokio::fs::read_to_string(&index_path)
        .await
        .map_err(|e| AppError::Internal(format!("Lecture index.html : {e}")))?;

    let cfg = state.store.get_config().await.ok();
    let (p1, p2, welcome, slug) = match cfg {
        Some(c) => (c.partner_one, c.partner_two, c.welcome_message, c.public_slug),
        None => (
            "Amir".to_string(),
            "Leslie".to_string(),
            "Laissez-leur un message de votre voix en moins de 2 minutes.".to_string(),
            "amir-et-leslie".to_string(),
        ),
    };

    let couple = format!("{p1} & {p2}");
    let title = format!("Un message pour {couple} 💌");
    let desc = format!("{welcome} — Laissez un vœu audio ou vidéo pour le mariage de {couple}.");
    let og_image = format!("{}/og-image.png", state.config.public_app_url);
    let page_url = format!("{}/{slug}", state.config.public_app_url);

    let meta_block = format!(
        r##"<meta name="description" content="{desc}" />
    <meta name="theme-color" content="#FAF6F0" />
    <meta property="og:type" content="website" />
    <meta property="og:title" content="{title}" />
    <meta property="og:description" content="{desc}" />
    <meta property="og:url" content="{page_url}" />
    <meta property="og:image" content="{og_image}" />
    <meta property="og:image:width" content="1200" />
    <meta property="og:image:height" content="630" />
    <meta name="twitter:card" content="summary_large_image" />
    <meta name="twitter:title" content="{title}" />
    <meta name="twitter:description" content="{desc}" />
    <meta name="twitter:image" content="{og_image}" />
    <link rel="manifest" href="/manifest.webmanifest" />
    <link rel="icon" type="image/svg+xml" href="/favicon.svg" />
    <link rel="apple-touch-icon" href="/icon-192.png" />"##,
        desc = html_escape(&desc),
        title = html_escape(&title),
        page_url = html_escape(&page_url),
        og_image = html_escape(&og_image),
    );

    let patched = raw_html
        .replace(
            "<title>Amir &amp; Leslie — Carnet de vœux</title>",
            &format!("<title>{}</title>", html_escape(&title)),
        )
        .replace("</head>", &format!("{meta_block}\n  </head>"));

    Ok(Html(patched).into_response())
}

pub async fn manifest_webmanifest(State(state): State<AppState>) -> impl IntoResponse {
    let couple = match state.store.get_config().await {
        Ok(c) => format!("{} & {}", c.partner_one, c.partner_two),
        Err(_) => "Amir & Leslie".to_string(),
    };

    let body = serde_json::json!({
        "name": format!("{couple} — Carnet de vœux"),
        "short_name": couple,
        "description": "Enregistrez un message audio ou vidéo pour les mariés.",
        "start_url": "/",
        "display": "standalone",
        "background_color": "#FAF6F0",
        "theme_color": "#C98B7B",
        "icons": [
            {
                "src": "/icon-192.png",
                "sizes": "192x192",
                "type": "image/png"
            },
            {
                "src": "/icon-512.png",
                "sizes": "512x512",
                "type": "image/png"
            }
        ]
    });

    let mut resp = (StatusCode::OK, body.to_string()).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/manifest+json; charset=utf-8"),
    );
    resp
}

pub async fn favicon_svg() -> impl IntoResponse {
    let svg_str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect width="64" height="64" rx="16" fill="#FAF6F0"/>
  <rect x="4" y="4" width="56" height="56" rx="13" fill="none" stroke="#C9A96E" stroke-width="2"/>
  <path d="M32 47 C32 47 16 36.5 16 25.5 C16 20.5 20 17 24.5 17 C27.8 17 30.6 18.9 32 21.6 C33.4 18.9 36.2 17 39.5 17 C44 17 48 20.5 48 25.5 C48 36.5 32 47 32 47 Z" fill="#C98B7B"/>
</svg>"##;
    let mut resp = (StatusCode::OK, svg_str).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("image/svg+xml; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    resp
}

pub async fn og_image_png() -> impl IntoResponse {
    let bytes = OG_PNG_CACHE.get_or_init(render_og_image_png);
    let mut resp = (StatusCode::OK, bytes.clone()).into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    resp
}

pub async fn pwa_icon_192() -> impl IntoResponse {
    let bytes = ICON_192_CACHE.get_or_init(|| render_square_icon_png(192));
    let mut resp = (StatusCode::OK, bytes.clone()).into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    resp
}

pub async fn pwa_icon_512() -> impl IntoResponse {
    let bytes = ICON_512_CACHE.get_or_init(|| render_square_icon_png(512));
    let mut resp = (StatusCode::OK, bytes.clone()).into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    resp
}

pub async fn qr_svg(
    State(state): State<AppState>,
    Query(query): Query<QrQuery>,
) -> Result<Response, AppError> {
    let cfg = state.store.get_config().await?;
    let target_url = format!("{}/{}", state.config.public_app_url, cfg.public_slug);

    let code = QrCode::with_error_correction_level(target_url.as_bytes(), EcLevel::M)
        .map_err(|e| AppError::Internal(format!("Génération QR SVG : {e}")))?;

    let svg_str = code
        .render::<svg::Color>()
        .min_dimensions(512, 512)
        .quiet_zone(true)
        .dark_color(svg::Color("#2B2420"))
        .light_color(svg::Color("#FAF6F0"))
        .build();

    let mut resp = (StatusCode::OK, svg_str).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("image/svg+xml; charset=utf-8"),
    );
    if query.download == Some(1) {
        resp.headers_mut().insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment; filename=\"Amir-Leslie_QR_Voeux.svg\""),
        );
    }
    Ok(resp)
}

pub async fn qr_png(
    State(state): State<AppState>,
    Query(query): Query<QrQuery>,
) -> Result<Response, AppError> {
    let cfg = state.store.get_config().await?;
    let target_url = format!("{}/{}", state.config.public_app_url, cfg.public_slug);

    let code = QrCode::with_error_correction_level(target_url.as_bytes(), EcLevel::M)
        .map_err(|e| AppError::Internal(format!("Génération QR PNG : {e}")))?;

    let modules = code.to_colors();
    let width = code.width();
    let quiet = 4usize;
    let total_modules = width + quiet * 2;
    let scale = (1024 / total_modules).max(12);
    let img_size = (total_modules * scale) as u32;

    let mut pixels = vec![0u8; (img_size * img_size * 3) as usize];
    // Fond ivoire #FAF6F0
    for chunk in pixels.chunks_exact_mut(3) {
        chunk[0] = 0xFA;
        chunk[1] = 0xF6;
        chunk[2] = 0xF0;
    }

    for my in 0..width {
        for mx in 0..width {
            if modules[my * width + mx] == qrcode::Color::Dark {
                let x0 = (mx + quiet) * scale;
                let y0 = (my + quiet) * scale;
                for dy in 0..scale {
                    let row = y0 + dy;
                    for dx in 0..scale {
                        let col = x0 + dx;
                        let idx = (row * img_size as usize + col) * 3;
                        pixels[idx] = 0x2B;
                        pixels[idx + 1] = 0x24;
                        pixels[idx + 2] = 0x20;
                    }
                }
            }
        }
    }

    let png_bytes = encode_rgb_png(img_size, img_size, &pixels)?;
    let mut resp = (StatusCode::OK, png_bytes).into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    if query.download == Some(1) {
        resp.headers_mut().insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment; filename=\"Amir-Leslie_QR_Voeux.png\""),
        );
    }
    Ok(resp)
}

fn encode_rgb_png(w: u32, h: u32, rgb: &[u8]) -> Result<Vec<u8>, AppError> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| AppError::Internal(format!("PNG header : {e}")))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| AppError::Internal(format!("PNG data : {e}")))?;
    }
    Ok(out)
}

fn blend_pixel(buf: &mut [u8], w: u32, h: u32, x: i32, y: i32, r: u8, g: u8, b: u8, alpha: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let idx = ((y as u32 * w + x as u32) * 3) as usize;
    let inv = 1.0 - alpha;
    buf[idx] = (buf[idx] as f32 * inv + r as f32 * alpha).round() as u8;
    buf[idx + 1] = (buf[idx + 1] as f32 * inv + g as f32 * alpha).round() as u8;
    buf[idx + 2] = (buf[idx + 2] as f32 * inv + b as f32 * alpha).round() as u8;
}

fn draw_ring(buf: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, radius: f32, thickness: f32, col: [u8; 3]) {
    let min_x = (cx - radius - thickness - 2.0).floor() as i32;
    let max_x = (cx + radius + thickness + 2.0).ceil() as i32;
    let min_y = (cy - radius - thickness - 2.0).floor() as i32;
    let max_y = (cy + radius + thickness + 2.0).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d = (((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() - radius).abs();
            if d <= thickness {
                let alpha = ((thickness - d).clamp(0.0, 1.5) / 1.5).clamp(0.0, 1.0);
                blend_pixel(buf, w, h, x, y, col[0], col[1], col[2], alpha);
            }
        }
    }
}

fn draw_heart(buf: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, scale: f32, col: [u8; 3]) {
    let r = (scale * 1.45) as i32;
    for dy in -r..=r {
        for dx in -r..=r {
            let nx = dx as f32 / scale;
            let ny = -dy as f32 / scale;
            let eq = (nx * nx + ny * ny - 1.0).powi(3) - nx * nx * ny * ny * ny;
            if eq <= 0.04 {
                let alpha = if eq <= -0.02 { 1.0 } else { (0.04 - eq) / 0.06 };
                blend_pixel(buf, w, h, cx as i32 + dx, cy as i32 + dy, col[0], col[1], col[2], alpha.clamp(0.0, 1.0));
            }
        }
    }
}

fn render_og_image_png() -> Vec<u8> {
    let w = 1200u32;
    let h = 630u32;
    let mut buf = vec![0u8; (w * h * 3) as usize];

    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            // Fond dégradé ivoire chaud + halos vieux rose / champagne
            let rose_dist = ((fx - 0.18).powi(2) + (fy - 0.25).powi(2)).sqrt();
            let gold_dist = ((fx - 0.84).powi(2) + (fy - 0.78).powi(2)).sqrt();
            let rose_w = (1.0 - (rose_dist / 0.52).min(1.0)).powi(2) * 0.22;
            let gold_w = (1.0 - (gold_dist / 0.50).min(1.0)).powi(2) * 0.18;

            let r = (250.0 * (1.0 - rose_w - gold_w) + 201.0 * rose_w + 201.0 * gold_w).round() as u8;
            let g = (246.0 * (1.0 - rose_w - gold_w) + 139.0 * rose_w + 169.0 * gold_w).round() as u8;
            let b = (240.0 * (1.0 - rose_w - gold_w) + 123.0 * rose_w + 110.0 * gold_w).round() as u8;
            let idx = ((y * w + x) * 3) as usize;
            buf[idx] = r;
            buf[idx + 1] = g;
            buf[idx + 2] = b;
        }
    }

    // Carte centrale blanche #FFFFFF (880 x 430)
    let cx0 = 160u32;
    let cy0 = 100u32;
    let cw = 880u32;
    let ch = 430u32;
    for y in cy0..(cy0 + ch) {
        for x in cx0..(cx0 + cw) {
            let is_border = x <= cx0 + 2 || x >= cx0 + cw - 3 || y <= cy0 + 2 || y >= cy0 + ch - 3;
            let is_inner_gold = (x == cx0 + 18 || x == cx0 + cw - 19) && (y >= cy0 + 18 && y <= cy0 + ch - 19)
                || (y == cy0 + 18 || y == cy0 + ch - 19) && (x >= cx0 + 18 && x <= cx0 + cw - 19);
            if is_border || is_inner_gold {
                blend_pixel(&mut buf, w, h, x as i32, y as i32, 0xC9, 0xA9, 0x6E, 0.72);
            } else {
                blend_pixel(&mut buf, w, h, x as i32, y as i32, 0xFF, 0xFF, 0xFF, 0.88);
            }
        }
    }

    // Alliances entrelacées dorées + cœur terracotta au centre
    draw_ring(&mut buf, w, h, 560.0, 265.0, 56.0, 4.0, [0xC9, 0xA9, 0x6E]);
    draw_ring(&mut buf, w, h, 640.0, 265.0, 56.0, 4.0, [0xC9, 0xA9, 0x6E]);
    draw_heart(&mut buf, w, h, 600.0, 395.0, 26.0, [0xC9, 0x8B, 0x7B]);

    encode_rgb_png(w, h, &buf).unwrap_or_default()
}

fn render_square_icon_png(size: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (size * size * 3) as usize];
    for chunk in buf.chunks_exact_mut(3) {
        chunk[0] = 0xFA;
        chunk[1] = 0xF6;
        chunk[2] = 0xF0;
    }
    let s = size as f32;
    draw_ring(&mut buf, size, size, s * 0.5, s * 0.5, s * 0.42, (s * 0.025).max(2.0), [0xC9, 0xA9, 0x6E]);
    draw_heart(&mut buf, size, size, s * 0.5, s * 0.52, s * 0.16, [0xC9, 0x8B, 0x7B]);
    encode_rgb_png(size, size, &buf).unwrap_or_default()
}
