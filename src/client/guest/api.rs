use gloo_net::http::Request;
use serde::de::DeserializeOwned;
use serde::Serialize;
use uuid::Uuid;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::client::api::ClientError;
use crate::shared::format::percent_encode_component;
use crate::shared::models::{
    ApiErrorBody, GenericOkResponse, LinkOpenRequest, LinkOpenResponse, MyMessagesResponse,
    PublicConfigResponse,
};

async fn parse_pub<T: DeserializeOwned>(resp: gloo_net::http::Response) -> Result<T, ClientError> {
    let status = resp.status();
    if resp.ok() {
        resp.json::<T>().await.map_err(|e| ClientError {
            status,
            message: format!("Réponse invalide : {e}"),
            retry_after_seconds: None,
        })
    } else {
        let body = resp.json::<ApiErrorBody>().await.ok();
        Err(ClientError {
            status,
            message: body
                .as_ref()
                .map(|b| b.error.clone())
                .unwrap_or_else(|| "Une erreur est survenue. Merci de réessayer.".to_string()),
            retry_after_seconds: body.and_then(|b| b.retry_after_seconds),
        })
    }
}

pub async fn get_public_config(slug: Option<&str>) -> Result<PublicConfigResponse, ClientError> {
    let url = match slug.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => format!("/api/public/config?slug={}", percent_encode_component(s)),
        None => "/api/public/config".to_string(),
    };
    let resp = Request::get(&url).send().await.map_err(|e| ClientError {
        status: 0,
        message: format!("Connexion impossible : {e}"),
        retry_after_seconds: None,
    })?;
    parse_pub(resp).await
}

pub async fn record_link_open(
    session_id: &str,
    guest_slug: Option<&str>,
) -> Result<LinkOpenResponse, ClientError> {
    let body = LinkOpenRequest {
        session_id: session_id.to_string(),
        guest_slug: guest_slug.map(str::to_string),
    };
    let resp = Request::post("/api/public/link-open")
        .json(&body)
        .map_err(|e| ClientError {
            status: 0,
            message: format!("JSON : {e}"),
            retry_after_seconds: None,
        })?
        .send()
        .await
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Connexion impossible : {e}"),
            retry_after_seconds: None,
        })?;
    parse_pub(resp).await
}

pub async fn get_my_messages(edit_token: &str) -> Result<MyMessagesResponse, ClientError> {
    let resp = Request::get("/api/public/my-message")
        .header("X-Edit-Token", edit_token)
        .send()
        .await
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Connexion impossible : {e}"),
            retry_after_seconds: None,
        })?;
    parse_pub(resp).await
}

pub async fn delete_my_message(id: Uuid, edit_token: &str) -> Result<GenericOkResponse, ClientError> {
    let resp = Request::delete(&format!("/api/public/my-message?id={id}"))
        .header("X-Edit-Token", edit_token)
        .send()
        .await
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Connexion impossible : {e}"),
            retry_after_seconds: None,
        })?;
    parse_pub(resp).await
}

/// Charge le module JS d'enregistrement à la demande uniquement (import dynamique).
pub async fn load_recorder_module() -> Result<JsValue, String> {
    let loader = js_sys::Function::new_no_args("return import('/assets/guest_recorder.js');");
    let promise_val = loader
        .call0(&JsValue::NULL)
        .map_err(|e| format!("Chargement du module d'enregistrement impossible : {e:?}"))?;
    let promise: js_sys::Promise = promise_val
        .dyn_into()
        .map_err(|_| "Promesse d'import invalide".to_string())?;
    JsFuture::from(promise)
        .await
        .map_err(|e| format!("Import dynamique échoué : {e:?}"))
}

pub fn call_js_sync(module: &JsValue, name: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let fn_val = js_sys::Reflect::get(module, &JsValue::from_str(name))
        .map_err(|_| format!("Fonction {name} introuvable"))?;
    let func: js_sys::Function = fn_val
        .dyn_into()
        .map_err(|_| format!("{name} n'est pas une fonction"))?;
    let js_args = js_sys::Array::new();
    for a in args {
        js_args.push(a);
    }
    func.apply(module, &js_args)
        .map_err(|e| format!("Erreur {name} : {e:?}"))
}

pub async fn call_js_async(module: &JsValue, name: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let res = call_js_sync(module, name, args)?;
    let promise: js_sys::Promise = res
        .dyn_into()
        .map_err(|_| format!("{name} n'a pas retourné de promesse"))?;
    JsFuture::from(promise)
        .await
        .map_err(|e| extract_js_error(&e))
}

fn extract_js_error(val: &JsValue) -> String {
    if let Some(s) = val.as_string() {
        return s;
    }
    if let Ok(msg) = js_sys::Reflect::get(val, &JsValue::from_str("message"))
        && let Some(s) = msg.as_string()
    {
        return s;
    }
    "Une erreur technique est survenue.".to_string()
}

pub fn to_js_value<T: Serialize>(v: &T) -> JsValue {
    let json = serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string());
    js_sys::JSON::parse(&json).unwrap_or(JsValue::NULL)
}

pub fn get_str_prop(obj: &JsValue, key: &str) -> Option<String> {
    js_sys::Reflect::get(obj, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_string())
}

pub fn get_bool_prop(obj: &JsValue, key: &str) -> bool {
    js_sys::Reflect::get(obj, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

pub fn get_f64_prop(obj: &JsValue, key: &str) -> Option<f64> {
    js_sys::Reflect::get(obj, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_f64())
}

pub fn get_peaks_prop(obj: &JsValue, key: &str) -> Vec<f32> {
    let Ok(val) = js_sys::Reflect::get(obj, &JsValue::from_str(key)) else {
        return Vec::new();
    };
    let Ok(arr) = val.dyn_into::<js_sys::Array>() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| v.as_f64().map(|x| x as f32))
        .collect()
}

pub fn make_cb_f64(mut f: impl FnMut(f64) + 'static) -> Closure<dyn FnMut(JsValue)> {
    Closure::wrap(Box::new(move |val: JsValue| {
        f(val.as_f64().unwrap_or(0.0));
    }))
}

pub fn make_cb_bool(mut f: impl FnMut(bool) + 'static) -> Closure<dyn FnMut(JsValue)> {
    Closure::wrap(Box::new(move |val: JsValue| {
        f(val.as_bool().unwrap_or(false));
    }))
}

pub fn make_cb_unit(mut f: impl FnMut() + 'static) -> Closure<dyn FnMut()> {
    Closure::wrap(Box::new(move || f()))
}

pub fn make_cb_js(mut f: impl FnMut(JsValue) + 'static) -> Closure<dyn FnMut(JsValue)> {
    Closure::wrap(Box::new(move |val: JsValue| f(val)))
}
