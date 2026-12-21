use super::*;
use anyhow::{Result, ensure};
use serde_json::json;
fn progress(s: &str, n: u64, t: u64) {
    if n == 0 || n == t {
        println!("{s}")
    }
}
#[test]
fn z_image_bundle() {
    let asset = |name: &str| types::Asset {
        name: name.into(),
        ..Default::default()
    };
    let mut m = types::Model {
        kind: "image".into(),
        name: "Z-Image-Turbo".into(),
        repo: "MaziyarPanahi/Qwen3-4B-GGUF".into(),
        quant: "Q4_K_M".into(),
        file_date: "2025-04-28".into(),
        files: vec![asset("Qwen3-4B.Q4_K_M.gguf"), types::Asset {
            url: "https://huggingface.co/leejet/Z-Image-Turbo-GGUF/resolve/main/z_image_turbo-Q4_K.gguf".into(),
            ..asset("z_image_turbo-Q4_0.gguf")
        }, asset("ae.safetensors")],
        ..Default::default()
    };
    catalog::fix_image_metadata(&mut m);
    assert_eq!(m.repo, "leejet/Z-Image-Turbo-GGUF");
    assert_eq!(m.quant, "Q4_K");
    assert!(m.file_date.is_empty());
    assert_eq!(catalog::primary_index(&m), 1);
    for _ in 0..3 {
        let parts = catalog::z_image_parts(&m).unwrap();
        assert_eq!(parts.llm.name, "Qwen3-4B.Q4_K_M.gguf");
        assert_eq!(parts.diffusion.name, "z_image_turbo-Q4_0.gguf");
        for id in ["sd-cpu", "sd-vulkan"] {
            assert!(engine::format_limit(id, &m).is_empty());
        }
        assert!(!engine::format_limit("llama-cpu", &m).is_empty());
        let mut incomplete = m.clone();
        incomplete.files.pop();
        assert!(!engine::format_limit("sd-cpu", &incomplete).is_empty());
        m.files.rotate_left(1);
    }
    m.files[1].name = "z_image_turbo-Q4_K-00001-of-00002.gguf".into();
    assert!(!engine::format_limit("sd-cpu", &m).is_empty());
    m.files[1].name = "z_image_turbo/other.gguf".into();
    assert!(catalog::z_image_parts(&m).is_none());
    m.files = vec![asset("z_image_turbo.safetensors")];
    assert!(!engine::format_limit("sd-cpu", &m).is_empty());
    m.name = "Stable Diffusion".into();
    m.repo = "user/sd15".into();
    m.files = vec![asset("sd15.safetensors")];
    assert!(engine::format_limit("sd-cpu", &m).is_empty());
}

#[test]
fn nemotron_ultra_catalog() {
    let variants: Vec<_> = catalog::bundled()
        .into_iter()
        .filter(|m| m.repo == "unsloth/NVIDIA-Nemotron-3-Ultra-550B-A55B-GGUF")
        .collect();
    assert_eq!(variants.len(), 22);
    assert_eq!(variants.iter().map(|m| m.files.len()).sum::<usize>(), 203);
    assert_eq!(variants[0].size, 188_031_516_192);
    assert_eq!(variants[0].quant, "UD-IQ1_M");
    let desktop = types::Hardware {
        ram: 32 << 30,
        ..Default::default()
    };
    let mut quants = std::collections::HashSet::new();
    for model in variants {
        assert!(quants.insert(model.quant.clone()), "{}", model.quant);
        assert!(!model.quant.is_empty() && model.kind == "text");
        assert_eq!((model.params_b, model.active_b), (550., 55.));
        assert!(model.file_date.starts_with("2026-06-04"));
        assert!(
            model
                .files
                .iter()
                .all(|f| f.url.contains(&model.revision) && f.sha256.len() == 64)
        );
        assert!(engine::blocked("llama-cpu", &model, &desktop).is_empty());
        assert_eq!(
            hardware::estimate(&model, &desktop, "llama-cpu", 16384, false).fit,
            "low"
        );
    }
}
#[test]
fn catalog_shapes() {
    let rows = catalog::bundled();
    assert!(rows.len() > 10);
    for m in &rows {
        assert!(
            m.size > 0
                && m.files
                    .iter()
                    .all(|f| f.url.starts_with("https://") && f.sha256.len() == 64),
            "{}",
            m.name
        )
    }
    assert_eq!(rows[0].quant, "AD-IQ3_S");
    assert!(rows.iter().any(|m| m.kind == "image"));
    assert!(rows.iter().any(|m| m.kind == "audio"));
    let hw = types::Hardware {
        gpu: "AMD Radeon Vega 11".into(),
        ..Default::default()
    };
    assert!(engine::blocked("llama-cpu", &rows[0], &hw).is_empty());
    assert!(!engine::blocked("strata", &rows[0], &hw).is_empty());
}
#[test]
#[ignore]
fn feeds() -> Result<()> {
    let app = library::App::new();
    for (source, q) in [
        ("github", ""),
        ("huggingface", ""),
        ("huggingface", "unsloth/Qwen4-35B-A3B-GGUF"),
    ] {
        let rows = app.dispatch(
            &json!({"op":"search","source":source,"q":q}),
            &progress,
            |_| {},
        )?;
        println!("{source} {q} entries {}", rows.as_array().unwrap().len());
        ensure!(!rows.as_array().unwrap().is_empty(), "No models");
        if q.is_empty() {
            let row = rows
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["kind"] == "text")
                .unwrap();
            let detail = app.dispatch(
                &json!({"op":"resolve","model":row["id"]}),
                &progress,
                |_| {},
            )?;
            println!("{} {}", row["name"], detail["model"]["size"]);
        }
    }
    Ok(())
}
#[test]
#[ignore]
fn real() -> Result<()> {
    let app = library::App::new();
    let init = app.dispatch(&json!({"op":"init"}), &progress, |_| {})?;
    println!("{}", init["hw"]);
    ensure!(
        init["rows"][0]["installed"] == true && init["rows"][0]["id"] == "atomic",
        "Preexisting AtomicChat not found"
    );
    ensure!(engine::active().is_none(), "Сервер уже используется");
    let _lock = library::operation()?;
    let item: types::Model = catalog::bundled()[0].clone();
    let dir = library::root().join("models").join(&item.folder);
    for f in &item.files {
        net::download(f, &dir, &progress)?;
    }
    let selected = types::Installed {
        path: dir.join(&item.files[0].name),
        model: item,
        server_id: "qwen4-local".into(),
    };
    let mut launch = types::Launch {
        root: library::root(),
        engine: std::env::var("LLM_TEST_ENGINE").unwrap_or_else(|_| "llama-cpu".into()),
        client: "chat".into(),
        mtp: false,
        selected: selected.clone(),
        installed: vec![selected],
        hardware: hardware::detect(&dir),
        context: 32768,
    };
    let test = || -> Result<()> {
        let api = engine::start(&mut launch, &progress)?;
        let payload = json!({"model":launch.selected.server_id,"messages":[{"role":"user","content":"Write a numbered list of 15 programming languages, one per line."}],"max_tokens":64,"temperature":0,"cache_prompt":false});
        let reply = net::local(&api, "/chat/completions", Some(&payload), |_| {})?;
        println!(
            "{} {}",
            reply["choices"][0]["message"]["content"], reply["timings"]
        );
        ensure!(
            reply["usage"]["completion_tokens"]
                .as_u64()
                .unwrap_or_default()
                > 1,
            "Invalid reply"
        );
        let mut streamed = String::new();
        let reply = net::local(
            &api,
            "/chat/completions",
            Some(
                &json!({"model":launch.selected.server_id,"messages":[{"role":"user","content":"Напиши слово привет"}],"stream":true,"max_tokens":10}),
            ),
            |s| streamed.push_str(s),
        )?;
        println!("stream {streamed} {}", reply["timings"]);
        ensure!(!streamed.is_empty(), "No stream");
        Ok(())
    };
    let result = {
        let mut f = test;
        f()
    };
    engine::stop(&progress)?;
    result
}

#[test]
#[ignore]
fn speech_install() -> Result<()> {
    let _lock = library::operation()?;
    ensure!(engine::active().is_none(), "Сервер уже используется");
    let scratch = std::env::temp_dir().join(format!("LLM-test-{}", engine::timestamp()));
    let m = catalog::bundled()
        .into_iter()
        .find(|m| m.files[0].name == "ggml-tiny-q5_1.bin")
        .unwrap();
    let path = net::download(&m.files[0], &scratch, &progress)?;
    let selected = types::Installed {
        path,
        model: m,
        server_id: "test".into(),
    };
    let mut launch = types::Launch {
        root: scratch.clone(),
        engine: "whisper".into(),
        selected,
        context: 32768,
        ..Default::default()
    };
    let test = engine::start(&mut launch, &progress).and_then(|_| {
        let r = net::curl()
            .args(["--noproxy", "*", "--max-time", "15", engine::BASE])
            .output()?;
        ensure!(
            r.status.success()
                && String::from_utf8_lossy(&r.stdout)
                    .to_lowercase()
                    .contains("html"),
            "Интерфейс Whisper не открылся"
        );
        println!("whisper ui {} bytes", r.stdout.len());
        Ok(())
    });
    engine::stop(&progress)?;
    if test.is_ok() && scratch.parent() == Some(std::env::temp_dir().as_path()) {
        std::fs::remove_dir_all(&scratch)?
    }
    test
}

#[test]
fn files_and_memory() {
    for name in [
        "../bad.gguf",
        "CON.bin",
        "a:stream",
        "a\\b",
        "aux.",
        "..",
        "C:\\a",
    ] {
        assert!(net::safe_name(name).is_err());
    }
    let hw = types::Hardware {
        cpu: "Ryzen 5 3400G".into(),
        gpu: "AMD Radeon Vega 11".into(),
        ram: 30 << 30,
        available: 25 << 30,
        vram: 2 << 30,
        cores: 4,
        ..Default::default()
    };
    let m = catalog::bundled().remove(0);
    let r = hardware::estimate(&m, &hw, "llama-cpu", 32768, false);
    assert_eq!(r.fit, "good");
    assert!(!r.rate.is_empty());
    assert!(hardware::estimate(&m, &hw, "llama-cpu", 131072, true).memory > r.memory);
    assert!(!engine::blocked("llama-cuda", &m, &hw).is_empty());
    assert_eq!(hardware::bits("HC-Q3_K_M"), 3.0);
    assert_eq!(hardware::bits("IQ3_XXS"), 3.0);
    assert_eq!(hardware::bits("BF16"), 16.0);
    assert_eq!(library::sender_id("atomic"), "qwen4-local");
    assert_eq!(library::sender_id("gsq"), "qwen4-gsq");
}
#[test]
fn detect_shards() -> Result<()> {
    let dir = std::env::temp_dir().join(format!(
        "llm-split-{}-{}",
        std::process::id(),
        engine::timestamp()
    ));
    std::fs::create_dir(&dir)?;
    let first = dir.join("Test-Coder-3B-Q4_K_M-00001-of-00002.gguf");
    let second = dir.join("Test-Coder-3B-Q4_K_M-00002-of-00002.gguf");
    let mut buffer = vec![0u8; 1200];
    buffer[..4].copy_from_slice(b"GGUF");
    std::fs::write(&first, &buffer)?;
    assert!(catalog::identify_local(&first).is_none());
    std::fs::write(&second, &buffer)?;
    assert!(catalog::identify_local(&second).is_none());
    let m = catalog::identify_local(&first).unwrap();
    assert_eq!(m.size, 2400);
    assert_eq!(m.files.len(), 2);
    assert_eq!(m.quant, "Q4_K_M");
    assert!(m.categories.iter().any(|c| c == "Программирование"));
    std::fs::remove_file(first)?;
    std::fs::remove_file(second)?;
    std::fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn universal_catalog() -> Result<()> {
    let rows = catalog::bundled();
    let basalt = rows
        .iter()
        .filter(|m| m.files[0].name.ends_with(".basalt"))
        .collect::<Vec<_>>();
    assert!(basalt.len() >= 25);
    assert!(basalt.iter().any(|m| m.name.contains("Mistral")));
    assert!(basalt.iter().any(|m| m.name.contains("DeepSeek")));
    assert!(basalt.iter().any(|m| m.name.contains("Gemma")));
    assert!(
        rows.iter()
            .all(|m| !m.file_date.is_empty() && !m.published.is_empty())
    );
    let no_gpu = types::Hardware::default();
    let engine_list = engine::options(&no_gpu);
    assert!(engine_list.len() >= 19);
    let client_list = clients::options();
    assert!(client_list.len() >= 10);
    for e in &engine_list {
        for asset in engine::artifacts(&e.id)? {
            net::safe_name(&asset.name)?;
            assert!(
                asset.url.starts_with("https://github.com/")
                    || asset.url.starts_with("https://codeload.github.com/")
            );
            assert!(asset.size > 0 && asset.sha256.len() == 64);
        }
    }
    for c in &client_list {
        for f in clients::artifacts(&c.id) {
            assert!(f.size > 0 && f.sha256.len() == 64);
            net::safe_name(&f.name)?
        }
    }
    for m in basalt {
        assert_eq!(m.kind, "text");
        if m.name.contains("Qwen4") {
            assert!(m.mtp);
        }
        if !m.quant.is_empty() {
            assert!(hardware::bits(&m.quant) > 0.0);
        }
        assert!(!engine::blocked("basalt", m, &no_gpu).is_empty());
        assert!(!engine::blocked("llama-cpu", m, &no_gpu).is_empty());
    }
    assert!(
        engine_list
            .iter()
            .any(|e| e.id == "basalt" && !e.blocked.is_empty())
    );
    assert!(!engine::supports_mtp("llamafile-cpu"));
    assert!(engine::supports_mtp("basalt"));
    Ok(())
}
#[test]
#[ignore]
fn project_feeds() -> Result<()> {
    for section in ["engines", "clients"] {
        let res = crate::discovery::projects(section, true)?;
        println!(
            "{section} {} sources {} projects",
            res["updated"],
            res["projects"].as_array().unwrap().len()
        );
        assert!(res["updated"].as_u64().unwrap() >= 1);
        assert!(res["projects"].as_array().unwrap().len() > 20)
    }
    let repo = crate::discovery::github("engines", "jesdga95/basalt", 1)?;
    assert_eq!(repo[0]["repo"], "jesdga95/basalt");
    Ok(())
}

#[test]
fn engine_families() {
    for (label, engine_name) in [
        ("Inkling-2-Mini-SQ-15.strata", "strata"),
        ("NemoChonk-Nano-95B-A7B.gguf", "strata"),
        ("Gemma-4-26B-A4B-it-Q4_K_M.gguf", "polystrata"),
        ("DeepSeek-V4-Flash-UD-IQ2_XXS.gguf", "polystrata"),
        ("Llama-3-8B-Instruct.gguf", "kobold-cpu"),
        ("Mistral-5-Nano-MXFP4.basalt", "basalt"),
    ] {
        let m = types::Model {
            files: vec![types::Asset {
                name: label.into(),
                ..Default::default()
            }],
            kind: "text".into(),
            ..Default::default()
        };
        assert_eq!(engine::format_limit(engine_name, &m), "", "{label}");
        assert!(!engine::format_limit("whisper", &m).is_empty());
        if label.ends_with(".gguf") {
            assert!(!engine::format_limit("basalt", &m).is_empty());
        }
    }
}
