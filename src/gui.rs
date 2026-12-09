//! Le dashboard : une fenêtre tao + une webview wry (WebKitGTK). La page est
//! embarquée dans le binaire et servie par le protocole `marches://`, qui
//! porte aussi une petite API JSON traitée ici.

use std::borrow::Cow;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::unix::WindowExtUnix;
use tao::window::WindowBuilder;
use wry::http::{Request, Response};
use wry::{WebViewBuilder, WebViewBuilderExtUnix};

use crate::cli;
use crate::config;
use crate::data::{self, Ctx};

const INDEX_HTML: &str = include_str!("dashboard.html");

#[derive(Debug)]
enum Ev {
    Show,
}

fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("marches-rs.sock")
}

/// Lien d'article : dans l'application sœur ft-rs si elle est installée et
/// que le lien est un article du FT, sinon dans le navigateur par défaut.
fn open_link(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let ft = dirs::home_dir().map(|h| h.join(".local/bin/ft-rs")).filter(|p| p.is_file());
    let mut cmd = match ft {
        Some(bin) if url.starts_with("https://www.ft.com/") => std::process::Command::new(bin),
        _ => std::process::Command::new("xdg-open"),
    };
    let _ = cmd
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn json_response(body: Value, status: u16) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header("Content-Type", "application/json; charset=utf-8")
        .header("Cache-Control", "no-store")
        .body(Cow::Owned(body.to_string().into_bytes()))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&b"{}"[..])))
}

fn error_response(msg: impl std::fmt::Display, status: u16) -> Response<Cow<'static, [u8]>> {
    json_response(json!({ "error": msg.to_string() }), status)
}

/// Valeur d'un paramètre de requête, décodée (`%XX`, `+`).
pub fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    query?.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == key).then(|| {
            let bytes = v.as_bytes();
            let mut out = Vec::new();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'%'
                    && i + 2 < bytes.len()
                    && let Some(b) =
                        std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
                {
                    out.push(b);
                    i += 3;
                    continue;
                }
                out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
                i += 1;
            }
            String::from_utf8_lossy(&out).into_owned()
        })
    })
}

/// Pilote NVIDIA sous Wayland : la synchronisation explicite fait tomber le
/// rendu DMA-BUF de WebKitGTK (« Error 71 (Protocol error) »). On ne la coupe
/// que dans ce cas, et jamais si l'utilisateur a déjà réglé la variable.
pub fn needs_nvidia_workaround(wayland: bool, nvidia_loaded: bool, already_set: bool) -> bool {
    wayland && nvidia_loaded && !already_set
}

fn apply_nvidia_workaround() {
    let wayland =
        std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland");
    let nvidia = Path::new("/proc/driver/nvidia/version").exists() || Path::new("/sys/module/nvidia_drm").exists();
    let set = std::env::var_os("__NV_DISABLE_EXPLICIT_SYNC").is_some();
    if needs_nvidia_workaround(wayland, nvidia, set) {
        // SAFETY: appelé au tout début de `run`, avant la création du moindre thread.
        unsafe { std::env::set_var("__NV_DISABLE_EXPLICIT_SYNC", "1") };
    }
}

/// Traite une requête `marches://app/api/…` (hors du fil de l'interface).
fn api(ctx: &Ctx, path: &str, query: Option<&str>) -> Response<Cow<'static, [u8]>> {
    let param = |k: &str| query_param(query, k).filter(|v| !v.trim().is_empty());
    match path {
        "/api/snapshot" => {
            let snap = data::snapshot(query_param(query, "force").is_some(), ctx);
            json_response(serde_json::to_value(&snap).unwrap_or(Value::Null), 200)
        }
        "/api/chart" => {
            let (sym, range) = (param("s").unwrap_or_default(), param("r").unwrap_or_else(|| "1D".into()));
            match data::chart(&sym, &range) {
                Ok(p) => json_response(serde_json::to_value(&p).unwrap_or(Value::Null), 200),
                Err(e) => error_response(e, 502),
            }
        }
        "/api/search" => match data::search(&param("q").unwrap_or_default()) {
            Ok(hits) => json_response(json!({ "hits": hits }), 200),
            Err(e) => error_response(e, 502),
        },
        "/api/watchlist" => {
            let path = config::watchlist_path();
            json_response(
                json!({ "items": ctx.watchlist(), "isDefault": !path.is_file(), "path": cli::tilde(&path) }),
                200,
            )
        }
        "/api/watch" => {
            if let Some(sym) = param("add") {
                match cli::watch_add(ctx, &sym, param("label").as_deref(), param("group").as_deref(), true) {
                    Ok((instrument, added)) => {
                        json_response(json!({ "ok": true, "added": added, "instrument": instrument }), 200)
                    }
                    Err(e) => error_response(e, 422),
                }
            } else if let Some(sym) = param("rm") {
                match cli::watch_remove(ctx, &[sym]) {
                    Ok(removed) => json_response(json!({ "ok": true, "removed": removed }), 200),
                    Err(e) => error_response(e, 422),
                }
            } else {
                error_response("add or rm expected", 400)
            }
        }
        _ => error_response("not found", 404),
    }
}

pub fn run(ctx: Ctx) {
    // Instance unique : si le dashboard tourne, on le ramène.
    let sock = socket_path();
    if let Ok(mut s) = UnixStream::connect(&sock) {
        let _ = s.write_all(b"show");
        return;
    }
    let _ = std::fs::remove_file(&sock);
    apply_nvidia_workaround();

    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    if let Ok(listener) = UnixListener::bind(&sock) {
        std::thread::spawn(move || {
            for mut conn in listener.incoming().flatten() {
                let mut buf = [0u8; 16];
                let _ = conn.read(&mut buf);
                let _ = proxy.send_event(Ev::Show);
            }
        });
    }

    let lang = ctx.lang;
    let window = match WindowBuilder::new()
        .with_title(lang.pick("Marchés", "Markets"))
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1440.0, 920.0))
        .with_min_inner_size(LogicalSize::new(720.0, 560.0))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!(
                "marches-rs: {}{}{e}",
                lang.pick("impossible d'ouvrir la fenêtre", "could not open the window"),
                lang.colon()
            );
            let _ = std::fs::remove_file(&sock);
            std::process::exit(1);
        }
    };

    let debug = std::env::var("MARCHES_DEBUG").as_deref() == Ok("1");
    // réglages lus par la page avant son premier rendu
    let boot = format!(
        "window.__MARCHES__ = {};",
        json!({ "lang": lang.code(), "version": cli::VERSION, "feeds": ctx.config.feeds.len() })
    );
    // MARCHES_DEBUG=1 : les erreurs JavaScript de la page sont recopiées sur la sortie d'erreur
    let boot = if debug {
        format!(
            "{boot}\nfor (const k of ['error', 'unhandledrejection']) window.addEventListener(k, e => {{ try {{ \
             window.ipc.postMessage(JSON.stringify({{ t: 'log', m: String(e.message || (e.reason && e.reason.message) || e.reason || k) + ' @' + (e.lineno || 0) }})); \
             }} catch (_) {{}} }});"
        )
    } else {
        boot
    };
    let ctx = Arc::new(ctx);
    let webview = WebViewBuilder::new()
        .with_devtools(debug)
        .with_background_color((14, 14, 17, 255))
        .with_initialization_script(&boot)
        .with_asynchronous_custom_protocol("marches".into(), move |_id, req: Request<Vec<u8>>, responder| {
            let path = req.uri().path().to_string();
            if path == "/" || path == "/index.html" {
                responder.respond(
                    Response::builder()
                        .header("Content-Type", "text/html; charset=utf-8")
                        .header("Cache-Control", "no-store")
                        .body(Cow::Borrowed(INDEX_HTML.as_bytes()))
                        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&b""[..]))),
                );
                return;
            }
            // le réseau ne doit jamais bloquer l'interface
            let (ctx, query) = (ctx.clone(), req.uri().query().map(str::to_string));
            std::thread::spawn(move || responder.respond(api(&ctx, &path, query.as_deref())));
        })
        .with_ipc_handler(move |req: Request<String>| {
            // seule la page du dashboard parle à l'IPC
            if !req.uri().to_string().starts_with("marches://") {
                return;
            }
            let Ok(msg) = serde_json::from_str::<Value>(req.body()) else { return };
            match msg.get("t").and_then(Value::as_str) {
                Some("open") => {
                    if let Some(url) = msg.get("url").and_then(Value::as_str) {
                        open_link(url);
                    }
                }
                Some("log") if debug => {
                    eprintln!("marches-rs: page: {}", msg.get("m").and_then(Value::as_str).unwrap_or_default());
                }
                _ => {}
            }
        })
        .with_url("marches://app/");
    let Some(vbox) = window.default_vbox() else {
        eprintln!("marches-rs: GTK");
        std::process::exit(1);
    };
    let webview = match webview.build_gtk(vbox) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("marches-rs: WebKitGTK{}{e}", lang.colon());
            let _ = std::fs::remove_file(&sock);
            std::process::exit(1);
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _ = &webview;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                let _ = std::fs::remove_file(socket_path());
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(Ev::Show) => {
                window.set_visible(true);
                window.set_focus();
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parametres_de_requete() {
        let q = Some("s=BTC.CM%3D&r=5D&force&q=total+energies&x=%E2%82%AC&bad=%zz%4");
        assert_eq!(query_param(q, "s").as_deref(), Some("BTC.CM="));
        assert_eq!(query_param(q, "r").as_deref(), Some("5D"));
        assert_eq!(query_param(q, "force").as_deref(), Some(""));
        assert_eq!(query_param(q, "q").as_deref(), Some("total energies"));
        assert_eq!(query_param(q, "x").as_deref(), Some("€"));
        assert_eq!(query_param(q, "bad").as_deref(), Some("%zz%4"));
        assert_eq!(query_param(q, "absent"), None);
        assert_eq!(query_param(None, "s"), None);
    }

    #[test]
    fn contournement_nvidia_seulement_si_utile() {
        assert!(needs_nvidia_workaround(true, true, false));
        assert!(!needs_nvidia_workaround(true, true, true));
        assert!(!needs_nvidia_workaround(false, true, false));
        assert!(!needs_nvidia_workaround(true, false, false));
    }

    #[test]
    fn api_route_inconnue() {
        let ctx = Ctx { lang: crate::i18n::Lang::En, config: config::Config::default() };
        assert_eq!(api(&ctx, "/api/nope", None).status(), 404);
        assert_eq!(api(&ctx, "/api/watch", Some("x=1")).status(), 400);
    }
}
