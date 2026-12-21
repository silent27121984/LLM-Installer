//! Local chat endpoint. OpenCode can also select another installed worker.
use super::{Server, images, process, router, timestamp};
use crate::{catalog, library, state_dir, types::Launch};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    process::Command,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Request, Response};

fn endpoint_file(pid: u32, mixed: bool) -> std::path::PathBuf {
    if mixed {
        state_dir().join("opencode-bridge.json")
    } else {
        state_dir().join(format!("chat-bridge-{pid}.json"))
    }
}

pub fn connect(l: &Launch, mixed: bool) -> Result<String> {
    let sd = Server::current().context("Сервер выключен")?;
    ensure!(
        sd.launch
            .as_ref()
            .is_some_and(|v| v.selected.path == l.selected.path
                && (mixed || v.selected.model.kind == "image")),
        "Модель сменилась"
    );
    let file = endpoint_file(sd.pid, mixed);
    let exe = std::env::current_exe()?;
    let endpoint = || -> Option<String> {
        let (pid, port): (u32, u16) = library::read(&file)?;
        let record = Server::capture(pid, l).ok()?;
        if record.path != exe || process::listener_pid_on(port).ok()? != pid {
            return None;
        }
        Some(format!("http://127.0.0.1:{port}/v1"))
    };
    if !mixed && let Some(api) = endpoint() {
        return Ok(api);
    }
    let mut child = Command::new(exe.clone())
        .arg(if mixed {
            "--opencode-bridge"
        } else {
            "--image-bridge"
        })
        .arg(sd.pid.to_string())
        .env_remove("HF_TOKEN")
        .creation_flags(0x08000000)
        .spawn()?;
    let until = Instant::now() + Duration::from_secs(12);
    while Instant::now() < until {
        if library::read::<(u32, u16)>(&file).is_some_and(|(pid, _)| pid == child.id())
            && let Some(api) = endpoint()
        {
            return Ok(api);
        }
        if child.try_wait()?.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(120));
    }
    let _ = child.kill();
    bail!("Не удалось открыть локальное подключение для чата")
}

pub fn serve(mixed: bool) -> Result<()> {
    let pid: u32 = std::env::args().nth(2).context("Нет сервера")?.parse()?;
    let session = Arc::new(router::Session::new(pid, mixed)?);
    let http = tiny_http::Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let addr = http.server_addr().to_ip().context("Адрес чата")?;
    let file = endpoint_file(pid, mixed);
    let own = (std::process::id(), addr.port());
    library::write(&file, &own)?;
    let owner = || library::read::<(u32, u16)>(&file) == Some(own);
    while session.alive() && owner() {
        if let Some(r) = http.recv_timeout(Duration::from_secs(1))? {
            let session = Arc::clone(&session);
            thread::spawn(move || {
                let _ = handle(r, &session, &addr.to_string());
            });
        }
    }
    if !mixed && owner() {
        let _ = std::fs::remove_file(file);
    }
    Ok(())
}

fn prompt(v: &Value, responses: bool) -> Option<String> {
    let source = if responses {
        &v["input"]
    } else {
        &v["messages"]
    };
    if responses && let Some(s) = source.as_str() {
        return Some(s.trim().to_owned());
    }
    let latest = source
        .as_array()?
        .iter()
        .rev()
        .find(|m| m["role"] == "user")?;
    let content = &latest["content"];
    if let Some(s) = content.as_str() {
        return Some(s.trim().to_owned());
    }
    let lines = content
        .as_array()?
        .iter()
        .filter(|part| matches!(part["type"].as_str(), Some("text" | "input_text")))
        .filter_map(|part| part["text"].as_str())
        .filter(|s| !s.trim_start().starts_with("<environment_context>"))
        .collect::<Vec<_>>();
    Some(lines.join("\n").trim().to_owned())
}
fn send_json(r: Request, code: u16, value: Value) -> Result<()> {
    r.respond(
        Response::from_string(value.to_string())
            .with_status_code(code)
            .with_header(
                Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap(),
            ),
    )?;
    Ok(())
}
fn error(r: Request, code: u16, msg: &str) -> Result<()> {
    send_json(
        r,
        code,
        json!({"error":{"message":msg,"type":"invalid_request_error"}}),
    )
}
fn handle(mut r: Request, session: &router::Session, addr: &str) -> Result<()> {
    let header = |name: &'static str| {
        r.headers()
            .iter()
            .find(|h| h.field.equiv(name))
            .map(|h| h.value.as_str())
    };
    if header("Host") != Some(addr) || header("Origin").is_some() {
        return error(r, 403, "Loopback clients only");
    }
    let models = &session.menu.installed;
    let route = r.url().split('?').next().unwrap_or("");
    if r.method() == &Method::Get && route == "/v1/models" {
        let rows: Vec<_>=models.iter().map(|m|json!({"id":m.server_id,"name":m.model.name,"object":"model","owned_by":"local","created":0})).collect();
        return send_json(r, 200, json!({"object":"list","data":rows}));
    }
    let responses = route == "/v1/responses";
    if r.method() != &Method::Post || (!responses && route != "/v1/chat/completions") {
        return error(r, 404, "Unknown endpoint");
    }
    if !header("Content-Type")
        .unwrap_or("")
        .starts_with("application/json")
    {
        return error(r, 415, "Expected JSON");
    }
    let mut buf = Vec::new();
    r.as_reader().take(4_194_305).read_to_end(&mut buf)?;
    if buf.len() > 4_194_304 {
        return error(r, 413, "Too large");
    }
    let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
        return error(r, 400, "Invalid JSON");
    };
    let Some(item) = models.iter().find(|m| v["model"] == m.server_id) else {
        return error(r, 400, "Select an installed local model");
    };
    let model = &item.server_id;
    if item.model.kind == "text" {
        if !v.is_object()
            || (!responses && !v["messages"].is_array())
            || (responses && v["input"].is_null())
        {
            return error(r, 400, "Missing messages");
        }
        let Ok(_lock) = library::operation() else {
            return error(r, 409, "Дождись завершения текущей операции");
        };
        return match session.select(item) {
            Ok(id) => router::forward(r, v, id, responses),
            Err(e) => error(r, 503, &format!("{e:#}")),
        };
    }
    let Some(text) = prompt(&v, responses).filter(|t| !t.is_empty() && t.chars().count() <= 1500)
    else {
        return error(r, 400, "Send an image description up to 1500 characters");
    };
    let turbo = catalog::z_image_parts(&item.model).is_some();
    let input = json!({"model":item.model.id,"text":text,"side":320,"steps":if turbo{8}else{20}});
    let Ok(lock) = library::operation() else {
        return error(r, 409, "Дождись завершения текущей операции");
    };
    if let Err(e) = session.select(item) {
        return error(r, 503, &format!("{e:#}"));
    }
    let task = move || {
        let _lock = lock;
        images::generate(&input).map(|result| {
            let path = result["path"].as_str().unwrap_or_default();
            format!("PNG · {path}")
        })
    };
    let reply = Reply {
        model: model.clone(),
        id: timestamp(),
        responses,
    };
    if v["stream"] != true {
        return match task() {
            Ok(s) => send_json(r, 200, reply.complete(&s)),
            Err(e) => error(r, 500, &e.to_string()),
        };
    }
    stream(r, reply, task)
}

fn stream(
    r: Request,
    reply: Reply,
    task: impl FnOnce() -> Result<String> + Send + 'static,
) -> Result<()> {
    let mut writer = r.into_writer();
    writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nTransfer-Encoding: chunked\r\n\r\n")?;
    chunk(&mut writer, &reply.begin())?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(task());
    });
    loop {
        match rx.recv_timeout(Duration::from_secs(7)) {
            Ok(data) => {
                let text = data.unwrap_or_else(|e| format!("Ошибка генерации · {e}"));
                chunk(&mut writer, &reply.finish(&text))?;
                writer.write_all(b"0\r\n\r\n")?;
                writer.flush()?;
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => chunk(&mut writer, ": working\n\n")?,
            Err(_) => break,
        }
    }
    Ok(())
}
fn chunk(w: &mut impl Write, s: &str) -> std::io::Result<()> {
    write!(w, "{:x}\r\n{s}\r\n", s.len())?;
    w.flush()
}

struct Reply {
    model: String,
    id: u128,
    responses: bool,
}
impl Reply {
    fn message(&self, text: &str) -> Value {
        json!({"id":format!("msg_{}",self.id),"type":"message","role":"assistant","status":"completed",
            "content":[{"type":"output_text","text":text,"annotations":[]}]})
    }
    fn complete(&self, text: &str) -> Value {
        if self.responses {
            json!({"id":format!("resp_{}",self.id),"object":"response","created_at":self.id/1000,
                "model":self.model,"status":"completed","output":[self.message(text)],"error":null,
                "usage":{"input_tokens":0,"output_tokens":0,"total_tokens":0}})
        } else {
            json!({"id":format!("chatcmpl-{}",self.id),"object":"chat.completion","created":self.id/1000,
                "model":self.model,"choices":[{"index":0,"message":{"role":"assistant","content":text},"finish_reason":"stop"}]})
        }
    }
    fn delta(&self, delta: Value, finish: Value) -> String {
        let value = json!({"id":format!("chatcmpl-{}",self.id),"object":"chat.completion.chunk","created":self.id/1000,
            "model":self.model,"choices":[{"index":0,"delta":delta,"finish_reason":finish}]});
        format!("data: {value}\n\n")
    }
    fn begin(&self) -> String {
        if !self.responses {
            return self.delta(json!({"role":"assistant","content":""}), Value::Null);
        }
        let mut r = self.complete("");
        r["status"] = json!("in_progress");
        r["output"] = json!([]);
        r["usage"] = Value::Null;
        let mut item = self.message("");
        item["status"] = json!("in_progress");
        item["content"] = json!([]);
        event(0, "response.created", json!({"response":r}))
            + &event(
                1,
                "response.output_item.added",
                json!({"output_index":0,"item":item}),
            )
            + &event(
                2,
                "response.content_part.added",
                json!({"item_id":item["id"],"output_index":0,"content_index":0,"part":{"type":"output_text","text":"","annotations":[]}}),
            )
    }
    fn finish(&self, text: &str) -> String {
        if !self.responses {
            return self.delta(json!({"content":text}), Value::Null)
                + &self.delta(json!({}), json!("stop"))
                + "data: [DONE]\n\n";
        }
        let item = self.message(text);
        event(
            3,
            "response.output_text.delta",
            json!({"item_id":item["id"],"output_index":0,"content_index":0,"delta":text}),
        ) + &event(
            4,
            "response.output_text.done",
            json!({"item_id":item["id"],"output_index":0,"content_index":0,"text":text}),
        ) + &event(
            5,
            "response.content_part.done",
            json!({"item_id":item["id"],"output_index":0,"content_index":0,"part":item["content"][0]}),
        ) + &event(
            6,
            "response.output_item.done",
            json!({"output_index":0,"item":item}),
        ) + &event(
            7,
            "response.completed",
            json!({"response":self.complete(text)}),
        )
    }
}
fn event(number: u32, name: &str, mut data: Value) -> String {
    data["type"] = json!(name);
    data["sequence_number"] = json!(number);
    format!("event: {name}\ndata: {data}\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Runs an installed chat client against an isolated loopback fixture"]
    fn client_stream() -> Result<()> {
        let http = tiny_http::Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
        let base = format!("http://{}/v1", http.server_addr());
        let folder = std::env::var_os("HARNESS_TEST_DIR").context("HARNESS_TEST_DIR")?;
        let file = std::path::Path::new(&folder).join("models.json");
        ensure!(!file.exists(), "Use a clean fixture directory");
        let model = "z-image-test";
        library::write(
            &file,
            &json!({"providers":{"z-local":{
                "baseUrl":base,"api":"openai-completions","apiKey":"local-only",
                "models":[{"id":model,"name":"Z-Image","input":["text"],"contextWindow":32768,"maxTokens":4096}],
                "compat":{"supportsStore":false,"supportsDeveloperRole":false,"supportsReasoningEffort":false,"maxTokensField":"max_tokens"}
            }}}),
        )?;
        let mut r = http
            .recv_timeout(Duration::from_secs(40))?
            .context("Client timeout")?;
        ensure!(r.url() == "/v1/chat/completions", "Incorrect path");
        let v: Value = serde_json::from_reader(r.as_reader())?;
        assert_eq!(v["model"], model);
        assert_eq!(prompt(&v, false).as_deref(), Some("Red apple"));
        assert_eq!(v["stream"], true);
        stream(
            r,
            Reply {
                model: model.into(),
                id: timestamp(),
                responses: false,
            },
            || Ok("PNG · apple.png".into()),
        )?;
        thread::sleep(Duration::from_millis(400));
        Ok(())
    }
    #[test]
    fn chat_and_responses() {
        let messages = json!([{"role":"system","content":"instructions"},{"role":"user","content":"old"},{"role":"assistant","content":"no"},{"role":"user","content":[{"type":"input_text","text":"apple"}]}]);
        for responses in [false, true] {
            let v = json!({"messages":messages,"input":messages});
            assert_eq!(prompt(&v, responses).as_deref(), Some("apple"));
            let r = Reply {
                model: "image-model".into(),
                responses,
                id: 123,
            };
            let stream = r.begin() + &r.finish("PNG · test.png");
            assert!(stream.contains("PNG · test.png"));
            assert!(stream.contains(if responses {
                "response.completed"
            } else {
                "[DONE]"
            }));
            assert!(r.complete("test").to_string().contains("test"));
        }
        assert!(
            prompt(
                &json!({"messages":[{"role":"system","content":"ignored"}]}),
                false
            )
            .is_none()
        );
    }
}
