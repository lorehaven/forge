//! What the live examples share: a way to talk to a running Gatehouse with `curl -k`, and checks that say what they check.

#![allow(dead_code, reason = "each example uses some of this")]

use std::process::Command;

use quench_serde::{Value, json};

pub struct Gate {
    pub base: String,
}

impl Gate {
    /// (status, body)
    pub fn call(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<String>,
    ) -> (u16, Value) {
        let mut cmd = Command::new("curl");
        cmd.args([
            "-sk",
            "-X",
            method,
            "-w",
            "\n%{http_code}",
            "-H",
            "content-type: application/json",
        ]);
        if let Some(token) = token {
            cmd.args(["-H", &format!("authorization: Bearer {token}")]);
        }
        if let Some(body) = body {
            cmd.args(["-d", &body]);
        }
        cmd.arg(format!("{}/gatehouse{path}", self.base));
        let out = String::from_utf8(cmd.output().expect("curl").stdout).expect("utf8");
        let (text, status) = out.rsplit_once('\n').expect("status line");
        (
            status.trim().parse().expect("status"),
            json::from_str(text).unwrap_or(Value::Null),
        )
    }
}

impl Gate {
    /// (status, the names of the cookies set), for a call a browser makes.
    pub fn cookies(&self, path: &str, body: &str) -> (u16, Vec<String>) {
        let out = Command::new("curl")
            .args([
                "-sk",
                "-i",
                "-X",
                "POST",
                "-H",
                "content-type: application/json",
                "-d",
                body,
            ])
            .arg(format!("{}/gatehouse{path}", self.base))
            .output()
            .expect("curl");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let status = text
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let names = text
            .lines()
            .filter_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("set-cookie:")
                    .map(|c| c.trim().split('=').next().unwrap_or("").to_string())
            })
            .collect();
        (status, names)
    }
}

pub fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

pub fn check(what: &str, ok: bool) {
    println!("{} {what}", if ok { "ok  " } else { "FAIL" });
    assert!(ok, "{what}");
}
