//! Attaching files on the phone: the Kotlin `files` plugin lets the person pick them and reads them in chunks; the bytes are
//! gathered here and handed to the host, which uploads them.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use quench_android_surface::{Bridge, Map, Value};
use quench_core::base64::STANDARD;
use sage_app::Msg;
use sage_host::Host;

/// The biggest file the phone sends (it is held whole while it is read).
pub const MAX_BYTES: usize = 25 * 1024 * 1024;
const MAX_BYTES_I64: i64 = 25 * 1024 * 1024;

type Tell = Rc<dyn Fn(Msg)>;

pub fn args(pairs: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(*key, value.clone());
    }
    Value::Object(map)
}

/// Asks the person for files and uploads each to the conversation (or project).
pub fn attach(
    bridge: &Bridge,
    host: &Arc<Host>,
    tell: &Tell,
    conversation_id: String,
    project_id: Option<String>,
) {
    let (bridge_next, host, tell) = (bridge.clone(), Arc::clone(host), Rc::clone(tell));
    bridge.call(
        "files",
        "pick_files",
        args(&[("multiple", Value::Bool(true))]),
        move |answer| {
            // Nothing picked (the person backed out) is not an error to show.
            let Ok(answer) = answer else { return };
            let uris: Vec<String> = answer
                .get("uris")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|u| u.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            for uri in uris {
                read_file(
                    &bridge_next,
                    &host,
                    &tell,
                    &conversation_id,
                    project_id.as_deref(),
                    uri,
                );
            }
        },
    );
}

/// Asks the camera for a photo and uploads it like a picked file.
pub fn capture(
    bridge: &Bridge,
    host: &Arc<Host>,
    tell: &Tell,
    conversation_id: String,
    project_id: Option<String>,
) {
    let (bridge_next, host, tell) = (bridge.clone(), Arc::clone(host), Rc::clone(tell));
    bridge.call("camera", "capture", args(&[]), move |answer| {
        // No photo (the person backed out, or there is no camera app) is not an upload.
        let Some(uri) = answer
            .ok()
            .and_then(|a| a.get("uri").and_then(Value::as_str).map(str::to_string))
        else {
            return;
        };
        read_file(
            &bridge_next,
            &host,
            &tell,
            &conversation_id,
            project_id.as_deref(),
            uri,
        );
    });
}

fn read_file(
    bridge: &Bridge,
    host: &Arc<Host>,
    tell: &Tell,
    conversation_id: &str,
    project_id: Option<&str>,
    uri: String,
) {
    let (bridge_next, host, tell) = (bridge.clone(), Arc::clone(host), Rc::clone(tell));
    let (conversation_id, project_id) =
        (conversation_id.to_string(), project_id.map(str::to_string));
    let asked = uri.clone();
    bridge.call(
        "files",
        "stat",
        args(&[("uri", Value::String(asked))]),
        move |answer| {
            let Ok(stat) = answer else {
                tell(Msg::Rejected("that file cannot be read".into()));
                return;
            };
            let name = stat
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("file")
                .to_string();
            let mime = stat
                .get("mime")
                .and_then(Value::as_str)
                .unwrap_or("application/octet-stream")
                .to_string();
            let size = stat.get("size").and_then(Value::as_i64).unwrap_or(-1);
            if size > MAX_BYTES_I64 {
                tell(Msg::Rejected(format!("{name}: bigger than 25 MB")));
                return;
            }
            let done: Rc<dyn Fn(Vec<u8>)> = {
                let (host, name, mime) = (Arc::clone(&host), name.clone(), mime);
                Rc::new(move |bytes| {
                    host.upload(
                        conversation_id.clone(),
                        project_id.clone(),
                        name.clone(),
                        mime.clone(),
                        bytes,
                    );
                })
            };
            read_chunks(
                &bridge_next,
                uri,
                name,
                0,
                Rc::new(RefCell::new(Vec::new())),
                done,
                tell,
            );
        },
    );
}

/// Reads the file a chunk at a time, then gives all of it to `done`.
fn read_chunks(
    bridge: &Bridge,
    uri: String,
    name: String,
    offset: usize,
    got: Rc<RefCell<Vec<u8>>>,
    done: Rc<dyn Fn(Vec<u8>)>,
    tell: Tell,
) {
    let again = bridge.clone();
    let asked = uri.clone();
    bridge.call(
        "files",
        "read",
        args(&[
            ("uri", Value::String(asked)),
            (
                "offset",
                Value::from(i64::try_from(offset).unwrap_or(i64::MAX)),
            ),
        ]),
        move |answer| {
            let chunk = answer.ok().and_then(|v| {
                let data = STANDARD
                    .decode(v.get("data").and_then(Value::as_str)?)
                    .ok()?;
                let eof = v.get("eof").and_then(Value::as_bool).unwrap_or(true);
                Some((data, eof))
            });
            let Some((data, eof)) = chunk else {
                tell(Msg::Rejected(format!("{name}: could not be read")));
                return;
            };
            got.borrow_mut().extend_from_slice(&data);
            if got.borrow().len() > MAX_BYTES {
                tell(Msg::Rejected(format!("{name}: bigger than 25 MB")));
            } else if eof || data.is_empty() {
                let bytes = std::mem::take(&mut *got.borrow_mut());
                done(bytes);
            } else {
                read_chunks(&again, uri, name, offset + data.len(), got, done, tell);
            }
        },
    );
}
