#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod catalog;
mod clients;
mod discovery;
mod engine;
mod hardware;
mod harness;
mod library;
#[cfg(target_os = "macos")]
mod mac;
mod net;
mod preferences;
mod skills;
#[cfg(all(test, windows))]
mod tests;
mod types;
mod updates;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Icon, Theme, WindowBuilder},
};
use wry::{WebContext, WebViewBuilder};

#[cfg(windows)]
const OPEN: &str = "explorer.exe";
#[cfg(target_os = "macos")]
const OPEN: &str = "/usr/bin/open";

#[cfg(test)]
thread_local! {static TEST_STATE:std::cell::RefCell<Option<PathBuf>>=const{std::cell::RefCell::new(None)};}
fn state_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(dir) = TEST_STATE.with(|s| s.borrow().clone()) {
        return dir;
    }
    static STATE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    STATE
        .get_or_init(|| {
            #[cfg(target_os = "macos")]
            {
                dirs::data_local_dir()
                    .expect("Application Support")
                    .join("LLM Installer/setup-state")
            }
            #[cfg(windows)]
            {
                let docs = dirs::document_dir().or_else(dirs::data_local_dir).unwrap();
                let legacy = docs.join("Codex/LocalAI/Qwen4/setup-state");
                let universal = docs.join("LLM Installer/setup-state");
                if !universal.exists()
                    && (legacy.join("llm-preferences.json").is_file()
                        || legacy.join("preferences.json").is_file()
                        || legacy.with_file_name("models").is_dir())
                {
                    legacy
                } else {
                    universal
                }
            }
        })
        .clone()
}

fn main() {
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--image-bridge" || s == "--opencode-bridge")
    {
        let mixed = std::env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--opencode-bridge");
        if let Err(e) = engine::bridge::serve(mixed) {
            eprintln!("{e:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = show() {
        rfd::MessageDialog::new()
            .set_title("LLM Installer")
            .set_description(format!("{e:#}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}
#[cfg(target_os = "macos")]
fn app_menu() -> anyhow::Result<muda::Menu> {
    use muda::{Menu, PredefinedMenuItem as Item, Submenu};
    let app = Submenu::with_items(
        "LLM Installer",
        true,
        &[
            &Item::about(None, None),
            &Item::separator(),
            &Item::hide(None),
            &Item::hide_others(None),
            &Item::show_all(None),
            &Item::separator(),
            &Item::quit(None),
        ],
    )?;
    let edit = Submenu::with_items(
        "Edit",
        true,
        &[
            &Item::undo(None),
            &Item::redo(None),
            &Item::separator(),
            &Item::cut(None),
            &Item::copy(None),
            &Item::paste(None),
            &Item::select_all(None),
        ],
    )?;
    let window = Submenu::with_items(
        "Window",
        true,
        &[
            &Item::minimize(None),
            &Item::fullscreen(None),
            &Item::close_window(None),
        ],
    )?;
    let menu = Menu::with_items(&[&app, &edit, &window])?;
    menu.init_for_nsapp();
    Ok(menu)
}
fn show() -> anyhow::Result<()> {
    std::fs::create_dir_all(state_dir())?;
    // Two process roles share one distributable. A harness never constructs the
    // installer's catalog, loads project feeds, or exposes installation commands.
    let target = std::env::args_os()
        .nth(1)
        .filter(|s| s == "--harness")
        .and_then(|_| std::env::args_os().nth(2))
        .map(|s| s.to_string_lossy().into_owned());
    let standalone = target.is_some();
    let app = (!standalone).then(|| Arc::new(library::App::new()));
    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    #[cfg(target_os = "macos")]
    let _menu = app_menu()?;
    let proxy = event_loop.create_proxy();
    let icon = Icon::from_rgba(include_bytes!("../assets/icon.rgba").to_vec(), 64, 64)?;
    let mut width = if standalone { 900. } else { 1350. };
    let mut height = 840.;
    if let Some(mon) = event_loop.primary_monitor() {
        let size = mon.size().to_logical::<f64>(mon.scale_factor());
        width = f64::min(width, size.width - 36.).max(if standalone { 520. } else { 935. });
        height = f64::min(height, size.height - 108.).max(575.);
    }
    let light =
        std::fs::read_to_string(state_dir().join("llm-theme.txt")).is_ok_and(|s| s == "light");
    let window = WindowBuilder::new()
        .with_theme(Some(if light { Theme::Light } else { Theme::Dark }))
        .with_title(if standalone {
            "LLM Harness"
        } else {
            "LLM Installer"
        })
        .with_window_icon(Some(icon))
        .with_inner_size(LogicalSize::new(width, height))
        .with_min_inner_size(LogicalSize::new(if standalone { 480. } else { 900. }, 545.))
        .build(&event_loop)?;
    let html = (if standalone {
        include_str!("ui/harness.html")
    } else {
        include_str!("ui/index.html")
    })
    .replace("INIT_PLATFORM", std::env::consts::OS)
    .replace("INIT_ARCH", std::env::consts::ARCH)
    .replace("INIT_PREFS", &serde_json::to_string(&preferences::load())?)
    .replace("APP_VERSION", env!("CARGO_PKG_VERSION"))
    .replace("INIT_THEME", if light { "light" } else { "dark" })
    .replace("/*FONT*/", include_str!("../assets/font.css"))
    .replace(
        "/*CSS*/",
        if standalone {
            concat!(
                include_str!("ui/app.css"),
                "\n",
                include_str!("ui/harness.css")
            )
        } else {
            concat!(
                include_str!("ui/app.css"),
                "\n",
                include_str!("ui/skills.css"),
                "\n",
                include_str!("ui/preferences.css")
            )
        },
    )
    .replace("<!--ICONS-->", include_str!("../assets/icons.svg"))
    .replace(
        "/*JS*/",
        if standalone {
            concat!(
                include_str!("ui/i18n.js"),
                "\n",
                include_str!("ui/app.lang.js"),
                "\n",
                include_str!("ui/help.lang.js"),
                "\n",
                include_str!("ui/projects.lang.js"),
                "\n",
                include_str!("ui/skills.lang.js"),
                "\n",
                include_str!("ui/common.js"),
                "\n",
                include_str!("ui/harness.js")
            )
        } else {
            concat!(
                include_str!("ui/i18n.js"),
                "\n",
                include_str!("ui/app.lang.js"),
                "\n",
                include_str!("ui/help.lang.js"),
                "\n",
                include_str!("ui/projects.lang.js"),
                "\n",
                include_str!("ui/skills.lang.js"),
                "\n",
                include_str!("ui/preferences.js"),
                "\n",
                include_str!("ui/projects.js"),
                "\n",
                include_str!("ui/versions.js"),
                "\n",
                include_str!("ui/skills.js"),
                "\n",
                include_str!("ui/common.js"),
                "\n",
                include_str!("ui/app.js")
            )
        },
    );
    let mut context = WebContext::new(Some(state_dir().join(if standalone {
        "harness-webview"
    } else {
        "webview"
    })));
    let view=WebViewBuilder::new_with_web_context(&mut context)
       .with_html(html)
       .with_navigation_handler(|s| s=="about:blank"||s.starts_with("data:text/html"))
       .with_devtools(cfg!(debug_assertions))
       .with_ipc_handler(move|message|{
          let Ok(v)=serde_json::from_str::<Value>(message.body())else{return};
          let Some(id)=v["id"].as_u64()else{return};
          if !standalone && v["op"]=="preferences" {
              let error=preferences::save(&v["value"]).err().map(|e|e.to_string());
              let _=proxy.send_event(format!("window.receive({})",json!({"id":id,"data":true,"error":error})));
              return
          }
          if !standalone && v["op"]=="theme" {
              let mode=if v["value"]=="light"{"light"}else{"dark"};
              let result=std::fs::write(state_dir().join("llm-theme.txt"),mode);
              if result.is_ok() {let _=proxy.send_event(mode.to_owned());}
              let _=proxy.send_event(format!("window.receive({})",json!({"id":id,"data":mode,"error":result.err().map(|e|e.to_string())})));
              return
          }
          let app=app.clone();let target=target.clone();let channel=proxy.clone();
          thread::spawn(move||{
              let send=move|msg:Value|{let _=channel.send_event(format!("window.receive({msg})"));};
              let last=Mutex::new(Instant::now()-Duration::from_secs(2));
              let progress_sender=send.clone();
              let progress=move|label:&str,n:u64,t:u64|{
                  let mut tick=last.lock().unwrap();
                  if n!=0&&n<t&&tick.elapsed()<Duration::from_millis(125){return}
                  *tick=Instant::now();
                  progress_sender(json!({"id":id,"progress":label,"cur":n,"total":t}));
              };
              let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
                  if let Some(model)=target {
                      harness::dispatch(&model,&v,|s|send(json!({"id":id,"delta":s})))
                  } else {
                      app.as_ref().unwrap().dispatch(&v,&progress,|_|{})
                  }
              }));
              let response=match result{
                  Ok(Ok(value))=>json!({"id":id,"data":value}),
                  Ok(Err(e))=>json!({"id":id,"error":format!("{e:#}")}),
                  Err(_)=>json!({"id":id,"error":"Не удалось выполнить операцию. Обнови каталог и повтори."}),
              };
              send(response);
          });
       }).build(&window)?;
    event_loop.run(move |event, _, control| {
        *control = ControlFlow::Wait;
        match event {
            Event::UserEvent(js) => match js.as_str() {
                "light" => window.set_theme(Some(Theme::Light)),
                "dark" => window.set_theme(Some(Theme::Dark)),
                _ => {
                    let _ = view.evaluate_script(&js);
                }
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control = ControlFlow::Exit;
            }
            _ => {}
        }
    })
}
