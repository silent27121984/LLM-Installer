//! The bundled client runs in its own process. It may use only the model that
//! was selected at launch. A stale chat must never post to a different model.
use crate::{
    engine,
    library::{self, field, operation, read, write},
    net, state_dir,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::process::Command;

pub fn open(model: &str, skill: &str) -> Result<()> {
    net::safe_name(model)?;
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("--harness").arg(model).env_remove("HF_TOKEN");
    if !skill.is_empty() && net::safe_name(skill).is_ok() {
        command.arg(skill);
    }
    command.spawn().context("Не удалось открыть LLM Harness")?;
    Ok(())
}

pub fn dispatch(model: &str, v: &Value, delta: impl FnMut(&str)) -> Result<Value> {
    let op = field(v, "op");
    match op {
        "cancel" => {
            net::CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
            return Ok(Value::Null);
        }
        #[cfg(windows)]
        "stopImage" => return engine::images::interrupt(),
        _ => {}
    }
    let _operation = if matches!(op, "chat" | "clear" | "generateImage") {
        Some(operation()?)
    } else {
        None
    };
    let mut current = library::status();
    if current["id"] != model {
        if op == "status" {
            return Ok(Value::Null);
        }
        bail!("Модель сменилась. Нажми «Старт»");
    }
    match op {
        "status" => {
            current["skill"] = json!(
                std::env::args_os()
                    .nth(3)
                    .unwrap_or_default()
                    .to_string_lossy()
            );
            Ok(current)
        }
        "messages" | "chat" | "clear" => {
            chat(op, model, field(v, "text"), field(v, "skill"), delta)
        }
        "skillChat" if field(v, "model") == model => crate::skills::dispatch(v),
        #[cfg(windows)]
        "generateImage" if field(v, "model") == model => engine::images::generate(v),
        #[cfg(windows)]
        "imageFolder" => engine::images::open_folder(),
        _ => bail!("Команда недоступна в LLM Harness"),
    }
}

fn chat(
    op: &str,
    model: &str,
    text: &str,
    skill: &str,
    mut delta: impl FnMut(&str),
) -> Result<Value> {
    let l = engine::active().context("Выбери текстовую модель и нажми «Старт»")?;
    ensure!(
        l.selected.model.kind == "text" && l.selected.model.id == model,
        "Для диалога нужна текстовая модель"
    );
    net::safe_name(&l.selected.model.id)?;
    let path = state_dir().join(format!("dialog-{}.json", l.selected.model.id));
    let mut messages: Vec<Value> = read(&path).unwrap_or_default();
    if op == "messages" {
        return Ok(json!(messages));
    }
    if op == "clear" {
        write(&path, &Vec::<Value>::new())?;
        return Ok(json!([]));
    }
    ensure!(!text.trim().is_empty(), "Введи сообщение");
    let instruction = crate::skills::chat_prompt(&l.selected.model.id, skill)?;
    let limit = (l.context as usize * 3 / 4)
        .saturating_sub(128)
        .saturating_sub(instruction.as_ref().map_or(0, |s| s.len() + 16));
    ensure!(
        text.len() + 16 <= limit,
        "Сообщение и инструкции не помещаются в окно. Увеличь контекст, отключи скилл или сократи текст."
    );
    messages.push(json!({"role":"user","content":text}));
    let mut used = 0;
    let mut at = messages.len();
    for msg in messages.iter().rev() {
        used += field(msg, "content").len() + 16;
        if used > limit {
            break;
        }
        at -= 1;
    }
    if messages[at]["role"] == "assistant" {
        at += 1
    }
    let mut answer = String::new();
    let mut request = Vec::new();
    if let Some(prompt) = instruction {
        request.push(json!({"role":"system","content":prompt}));
    }
    request.extend_from_slice(&messages[at..]);
    let body = json!({"model":l.selected.server_id,"messages":request,"temperature":0.6,"stream":true,"max_tokens":2048.min(l.context/4)});
    let reply = net::local(
        &format!("{}/v1", engine::BASE),
        "/chat/completions",
        Some(&body),
        |s| {
            answer.push_str(s);
            delta(s)
        },
    )?;
    if answer.is_empty() {
        answer = field(&reply["choices"][0]["message"], "content").into()
    }
    ensure!(
        !answer.trim().is_empty(),
        "Модель не вернула текст. Проверь шаблон диалога."
    );
    messages.push(json!({"role":"assistant","content":answer}));
    write(&path, &messages)?;
    Ok(json!({"answer":answer,"omitted":at,"rate":reply["timings"]["predicted_per_second"]}))
}
