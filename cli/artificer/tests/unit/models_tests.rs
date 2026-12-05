//! Tests of `artificer::models`.

use artificer::config::Server;

use artificer::models::*;
use std::io::Write;

fn put_string(buf: &mut Vec<u8>, s: &str) {
    buf.extend((s.len() as u64).to_le_bytes());
    buf.extend(s.as_bytes());
}

fn put_kv_u32(buf: &mut Vec<u8>, key: &str, v: u32) {
    put_string(buf, key);
    buf.extend(4u32.to_le_bytes());
    buf.extend(v.to_le_bytes());
}

#[quench_test::test]
fn reads_the_header_and_skips_arrays() {
    let mut b = Vec::new();
    b.extend(b"GGUF");
    b.extend(3u32.to_le_bytes());
    b.extend(0u64.to_le_bytes());
    b.extend(8u64.to_le_bytes());
    put_string(&mut b, "general.architecture");
    b.extend(8u32.to_le_bytes());
    put_string(&mut b, "demo");
    // a string array the reader must skip
    put_string(&mut b, "tokenizer.ggml.tokens");
    b.extend(9u32.to_le_bytes());
    b.extend(8u32.to_le_bytes());
    b.extend(2u64.to_le_bytes());
    put_string(&mut b, "hello");
    put_string(&mut b, "world");
    put_kv_u32(&mut b, "demo.block_count", 40);
    put_kv_u32(&mut b, "demo.embedding_length", 4096);
    put_kv_u32(&mut b, "demo.attention.head_count", 32);
    // per-layer array of kv heads: the largest wins
    put_string(&mut b, "demo.attention.head_count_kv");
    b.extend(9u32.to_le_bytes());
    b.extend(4u32.to_le_bytes());
    b.extend(3u64.to_le_bytes());
    for n in [4u32, 8, 4] {
        b.extend(n.to_le_bytes());
    }
    put_kv_u32(&mut b, "demo.context_length", 131_072);
    put_kv_u32(&mut b, "demo.full_attention_interval", 4);

    let dir = quench_core::tmp::TempDir::new().unwrap();
    let path = dir.path().join("m.gguf");
    std::fs::File::create(&path).unwrap().write_all(&b).unwrap();
    let info = read_gguf(&path).unwrap();
    assert_eq!(
        (info.arch.as_str(), info.blocks, info.heads, info.kv_heads),
        ("demo", 40, 32, 8)
    );
    assert_eq!(
        (info.head_dim, info.context_length, info.attention_interval),
        (128, 131_072, 4)
    );
    assert_eq!(info.file_bytes, b.len() as u64);

    // 10 attention blocks * 2 (K and V) * 8 heads * 128 dims * 8192 tokens * 2 bytes (f16) = 320 MiB
    let e = estimate(&info, 8192, "f16");
    assert!((e.kv_gib - 0.3125).abs() < 1e-6, "{}", e.kv_gib);
    assert!(estimate(&info, 8192, "q8_0").kv_gib < e.kv_gib);
}

#[quench_test::test]
fn rejects_files_that_are_not_gguf() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let path = dir.path().join("x.gguf");
    std::fs::write(&path, b"not a model at all").unwrap();
    assert!(
        read_gguf(&path)
            .unwrap_err()
            .to_string()
            .contains("not a GGUF")
    );
}

#[quench_test::test]
fn finds_first_shards_and_skips_projectors() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    for f in [
        "a-00001-of-00003.gguf",
        "a-00002-of-00003.gguf",
        "mmproj-f16.gguf",
        "b.gguf",
        "notes.txt",
    ] {
        std::fs::write(dir.path().join(f), b"x").unwrap();
    }
    let found: Vec<String> = find_ggufs(&[dir.path().to_path_buf()])
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(found, vec!["a-00001-of-00003.gguf", "b.gguf"]);
}

#[quench_test::test]
fn server_command_line_splits_the_context_across_slots() {
    let s = server_toml(
        "engine = \"llama\"\ngguf = \"/m/x.gguf\"\nport = 8102\ncontext = 16384\nslots = 2\nextra = [\"--no-mmap\"]\n",
    );
    assert_eq!(s.program(), "llama-server");
    let a = s.args("worker");
    let at = |flag: &str| a[a.iter().position(|x| x == flag).unwrap() + 1].clone();
    assert_eq!(at("-c"), "32768");
    assert_eq!(at("-np"), "2");
    assert_eq!(at("--alias"), "worker");
    assert_eq!(a.last().unwrap(), "--no-mmap");
}

#[quench_test::test]
fn a_drafting_server_is_recognised() {
    let server = |extra: &[&str]| -> Server {
        quench_serde::toml::from_str::<Server>(&format!(
            "engine = \"llama\"\ngguf = \"x\"\nport = 1\nextra = {extra:?}\n"
        ))
        .unwrap()
    };
    assert!(server(&["--spec-type", "draft-mtp", "--spec-draft-n-max", "3"]).drafts_with_a_model());
    assert!(!server(&["--spec-type", "ngram-mod"]).drafts_with_a_model());
    assert!(!server(&[]).drafts_with_a_model());
}

fn server_toml(text: &str) -> Server {
    quench_serde::toml::from_str::<Server>(text).unwrap()
}

fn flag(a: &[String], name: &str) -> Option<String> {
    a.iter().position(|x| x == name).map(|i| a[i + 1].clone())
}

#[quench_test::test]
fn bellows_gets_the_same_settings_in_its_own_flags() {
    let s = server_toml(
        "engine = \"bellows\"\ngguf = \"/m/x.gguf\"\nport = 8101\ncontext = 131072\ncache_type = \"q8_0\"\n\
         reasoning_budget = 3072\nreasoning_budget_message = \"Enough.\"\ngpu_memory_utilization = 0.8\n",
    );
    assert_eq!(s.program(), "bellows");
    let a = s.args("planner");
    assert_eq!(a[..2], ["serve".to_string(), "/m/x.gguf".to_string()]);
    assert_eq!(flag(&a, "--port").as_deref(), Some("8101"));
    assert_eq!(flag(&a, "--served-model-name").as_deref(), Some("planner"));
    assert_eq!(flag(&a, "--max-model-len").as_deref(), Some("131072"));
    assert_eq!(flag(&a, "--max-num-seqs").as_deref(), Some("1"));
    assert_eq!(flag(&a, "--kv-cache-dtype").as_deref(), Some("fp8"));
    assert_eq!(flag(&a, "--reasoning-parser").as_deref(), Some("qwen3"));
    assert_eq!(flag(&a, "--reasoning-budget").as_deref(), Some("3072"));
    assert_eq!(
        flag(&a, "--reasoning-budget-message").as_deref(),
        Some("Enough.")
    );
    assert_eq!(flag(&a, "--gpu-memory-utilization").as_deref(), Some("0.8"));
    // llama-server's own flags never reach bellows.
    assert!(flag(&a, "-ngl").is_none() && flag(&a, "-ctk").is_none());
    let f16 = server_toml("engine = \"bellows\"\ngguf = \"x\"\nport = 1\ncache_type = \"f16\"\n");
    assert_eq!(
        flag(&f16.args("w"), "--kv-cache-dtype").as_deref(),
        Some("auto")
    );
    assert!(flag(&f16.args("w"), "--reasoning-budget").is_none());
}

#[quench_test::test]
fn the_reasoning_budget_reaches_llama_server_too() {
    let s = server_toml(
        "engine = \"llama\"\ngguf = \"x\"\nport = 1\nreasoning_budget = 3072\nreasoning_budget_message = \"Enough.\"\n",
    );
    let a = s.args("planner");
    assert_eq!(flag(&a, "--reasoning-budget").as_deref(), Some("3072"));
    assert_eq!(
        flag(&a, "--reasoning-budget-message").as_deref(),
        Some("Enough.")
    );
}

#[quench_test::test]
fn a_bellows_server_has_no_drafter_and_a_binary_can_be_named() {
    let s = server_toml(
        "engine = \"bellows\"\nbinary = \"/opt/bellows\"\ngguf = \"x\"\nport = 1\nextra = [\"--spec-type\", \"draft-mtp\"]\n",
    );
    assert!(!s.drafts_with_a_model());
    assert_eq!(s.program(), "/opt/bellows");
}

#[quench_test::test]
fn bellows_is_the_default_engine() {
    let s = server_toml("gguf = \"/m/x.gguf\"\nport = 8101\n");
    assert_eq!(s.program(), "bellows");
    assert_eq!(s.args("planner")[0], "serve");
    assert!(flag(&s.args("planner"), "--speculative-config").is_none());
}

#[quench_test::test]
fn mtp_drafting_reaches_each_engine_in_its_own_flags() {
    let bellows = server_toml("gguf = \"x\"\nport = 1\nmtp = true\n");
    assert_eq!(
        flag(&bellows.args("p"), "--speculative-config").as_deref(),
        Some(r#"{"method":"mtp"}"#)
    );
    assert!(flag(&bellows.args("p"), "--spec-type").is_none());
    // One layer of the same model, no drafting context of its own.
    assert!(!bellows.drafts_with_a_model());
    let llama = server_toml("engine = \"llama\"\ngguf = \"x\"\nport = 1\nmtp = true\n");
    let a = llama.args("p");
    assert_eq!(flag(&a, "--spec-type").as_deref(), Some("draft-mtp"));
    assert_eq!(flag(&a, "--spec-draft-n-max").as_deref(), Some("3"));
    assert!(flag(&a, "--speculative-config").is_none());
    assert!(llama.drafts_with_a_model());
}
