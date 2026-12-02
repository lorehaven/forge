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
    let s = Server {
        gguf: "/m/x.gguf".into(),
        port: 8102,
        context: 16384,
        slots: 2,
        cache_type: "q8_0".into(),
        alias: None,
        extra: vec!["--no-mmap".into()],
    };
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
            "gguf = \"x\"\nport = 1\nextra = {extra:?}\n"
        ))
        .unwrap()
    };
    assert!(server(&["--spec-type", "draft-mtp", "--spec-draft-n-max", "3"]).drafts_with_a_model());
    assert!(!server(&["--spec-type", "ngram-mod"]).drafts_with_a_model());
    assert!(!server(&[]).drafts_with_a_model());
}
