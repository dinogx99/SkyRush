//! The model of a company, or a server of the owner's own, asked over the
//! net. It is used only when the owner chose it in the settings.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use serde_json::{Value, json};
use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, w};

use super::{Mind, Page, http, sense};
use crate::settings::{Settings, Tongue, firm_of};
use crate::vault::{self, Secret};

/// Said to models that no grammar holds.
const PLAIN: &str = "\n\nWrite only the lines themselves, each on a line of its own and exactly in the forms shown above. No Markdown, no code fences, no numbers in front, nothing before or after them.";

/// The forms that are allowed at this moment, as the engine on this computer
/// is held to them.
fn held(grammar: &str) -> String {
    if grammar.is_empty() { String::new() } else { format!("\n\nWhat you write must match this grammar (GBNF) exactly:\n{grammar}") }
}

/// Room for the plan and for what is thought before it.
const MOST: u32 = 6000;

#[derive(Debug, PartialEq)]
pub enum Fault {
    Stopped,
    /// The number of the answer, and what stands in it.
    Said(u32, String),
    Net(String),
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: made by WinHTTP and closed once.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn made(h: *mut c_void) -> Result<Handle, Fault> {
    if h.is_null() { Err(Fault::Net(windows::core::Error::from_thread().message())) } else { Ok(Handle(h)) }
}

/// Host, port, path and whether the line is closed. Without a closed line
/// only this computer itself is asked.
fn parts(url: &str) -> Result<(String, u16, String, bool), Fault> {
    let bad = |t: &str| Err(Fault::Net(t.into()));
    let (safe, rest) = match url.split_once("://") {
        Some(("https", r)) => (true, r),
        Some(("http", r)) => (false, r),
        _ => return bad("The address must begin with https://"),
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (name, port) = match host.rsplit_once(':') {
        Some((n, p)) => (n, p.parse().map_err(|_| Fault::Net("The address has a wrong port".into()))?),
        None => (host, if safe { 443 } else { 80 }),
    };
    if name.is_empty() || name.contains(['@', ' ', '?', '#']) {
        return bad("The address is not complete");
    }
    if !safe && name != "127.0.0.1" && !name.eq_ignore_ascii_case("localhost") {
        return bad("Only a server on this computer may be asked without https");
    }
    Ok((name.into(), port, format!("/{path}"), safe))
}

/// One request; every piece of the answer goes to `got` as it comes.
fn ask(url: &str, heads: &str, body: &[u8], got: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), Fault> {
    let (host, port, path, safe) = parts(url)?;
    let net = |e: windows::core::Error| Fault::Net(e.message());
    // SAFETY: every handle is closed once, inner ones first; all buffers
    // outlive the calls, which do not come back before they are done.
    unsafe {
        let s = made(WinHttpOpen(w!("SkyRush"), if safe { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY } else { WINHTTP_ACCESS_TYPE_NO_PROXY }, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(s.0, 8_000, 8_000, 30_000, 90_000).map_err(net)?;
        let c = made(WinHttpConnect(s.0, &HSTRING::from(host.as_str()), port, 0))?;
        let verb = if body.is_empty() { w!("GET") } else { w!("POST") };
        let r = made(WinHttpOpenRequest(c.0, verb, &HSTRING::from(path.as_str()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), if safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?;
        // The key goes to this one address and is led on to no other.
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_le_bytes())).map_err(net)?;
        let heads: Vec<u16> = heads.encode_utf16().collect();
        WinHttpSendRequest(r.0, Some(&heads), (!body.is_empty()).then_some(body.as_ptr().cast()), body.len() as u32, body.len() as u32, 0).map_err(net)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(net)?;
        let (mut code, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some((&raw mut code).cast()), &mut size, std::ptr::null_mut()).map_err(net)?;
        let mut bad = Vec::new();
        loop {
            let mut n = 0u32;
            WinHttpQueryDataAvailable(r.0, &mut n).map_err(net)?;
            if n == 0 {
                break;
            }
            let mut b = vec![0u8; n as usize];
            let mut read = 0u32;
            WinHttpReadData(r.0, b.as_mut_ptr().cast(), n, &mut read).map_err(net)?;
            b.truncate(read as usize);
            if code == 200 {
                if !got(&b) {
                    return Ok(());
                }
            } else if bad.len() < 20_000 {
                bad.extend(b);
            }
        }
        if code == 200 { Ok(()) } else { Err(Fault::Said(code, said(&bad))) }
    }
}

/// What a refusal says, without the rest.
fn said(body: &[u8]) -> String {
    let v: Value = serde_json::from_slice(body).unwrap_or_default();
    let v = if v.is_array() { v[0].clone() } else { v };
    let m = v["error"]["message"].as_str().or(v["message"].as_str()).or(v["error"].as_str()).unwrap_or("");
    m.chars().take(160).collect::<String>().replace('\n', " ")
}

/// The words in one line of the stream.
fn piece(line: &str) -> Option<Result<String, String>> {
    let v: Value = serde_json::from_str(line.trim().strip_prefix("data:")?.trim()).ok()?;
    if v["error"].is_object() {
        return Some(Err(said(line.trim().trim_start_matches("data:").as_bytes())));
    }
    let t = v["choices"][0]["delta"]["content"].as_str().or_else(|| (v["type"] == "content_block_delta").then(|| v["delta"]["text"].as_str()).flatten())?;
    Some(Ok(t.into()))
}

/// A line of the plan without what some models put around it.
fn clean(line: &str) -> &str {
    let mut l = line.trim();
    if l.starts_with("```") {
        return "";
    }
    l = l.strip_prefix("- ").or(l.strip_prefix("* ")).unwrap_or(l);
    if let Some((n, rest)) = l.split_once(". ")
        && !n.is_empty()
        && n.chars().all(|c| c.is_ascii_digit())
    {
        l = rest;
    }
    if l.len() > 2 && l.starts_with('`') && l.ends_with('`') { l[1..l.len() - 1].trim() } else { l.trim() }
}

pub struct Company {
    /// As the owner knows it.
    pub name: String,
    pub model: String,
    /// Print what it writes (trials only).
    pub tells: bool,
    base: String,
    tongue: Tongue,
    key: Secret,
    /// It refused the wishes for quick thinking: they are left out.
    plain: AtomicBool,
}

impl Company {
    pub fn new(name: &str, base: &str, tongue: Tongue, model: &str, key: Secret) -> Company {
        Company { name: name.into(), model: model.into(), tells: false, base: base.trim_end_matches('/').into(), tongue, key, plain: AtomicBool::new(false) }
    }

    pub fn chosen(s: &Settings) -> Result<Company, String> {
        let f = firm_of(&s.company).ok_or("no company is chosen")?;
        let key = vault::get(f.id);
        if key.is_none() && f.id != crate::settings::OWN {
            return Err(format!("{} needs your key: right-click my icon beside the clock, Settings", f.name));
        }
        parts(&s.base(f)).map_err(|e| Company::words(f.name, &s.model(f), &e))?;
        Ok(Company::new(f.name, &s.base(f), f.tongue, &s.model(f), key.unwrap_or(Secret(String::new()))))
    }

    fn heads(&self) -> String {
        // A key is one word: nothing in it can begin another line.
        let key: String = self.key.0.chars().filter(|c| c.is_ascii_graphic()).collect();
        let key = if key.is_empty() { String::new() } else if self.tongue == Tongue::Messages { format!("x-api-key: {key}\r\n") } else { format!("Authorization: Bearer {key}\r\n") };
        let version = if self.tongue == Tongue::Messages { "anthropic-version: 2026-10-21\r\n" } else { "" };
        format!("Content-Type: application/json\r\n{version}{key}")
    }

    fn words(name: &str, model: &str, f: &Fault) -> String {
        match f {
            Fault::Stopped => "stopped".into(),
            // What they write here holds a part of the key.
            Fault::Said(401 | 403, _) => format!("{name} does not accept the key"),
            Fault::Said(402, _) => format!("{name}: there is no credit left"),
            Fault::Said(404, _) => format!("{name} does not know the model {model}"),
            Fault::Said(429, m) => format!("{name}: too much was asked, or there is no credit. {m}"),
            Fault::Said(n, m) => format!("{name} refused ({n}). {m}"),
            Fault::Net(m) => format!("{name} cannot be reached. {}", m.trim()),
        }
    }

    /// `messages`: as "/chat/completions" takes them; pictures too.
    fn body(&self, messages: &Value, plain: bool) -> Value {
        match self.tongue {
            Tongue::Chat => {
                let mut b = json!({ "model": self.model, "messages": messages, "stream": true });
                if !plain {
                    b["reasoning_effort"] = json!("low");
                    b[if self.base.contains("api.openai.com") { "max_completion_tokens" } else { "max_tokens" }] = json!(MOST);
                }
                b
            }
            Tongue::Messages => {
                let all = messages.as_array().cloned().unwrap_or_default();
                let system: String = all.iter().filter(|m| m["role"] == "system").filter_map(|m| m["content"].as_str()).collect();
                let rest: Vec<Value> = all.iter().filter(|m| m["role"] != "system").map(|m| {
                    let content = match m["content"].as_array() {
                        Some(parts) => json!(parts.iter().map(|p| match p["image_url"]["url"].as_str().and_then(|u| u.split_once(";base64,")) {
                            Some((_, data)) => json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": data } }),
                            None => p.clone(),
                        }).collect::<Vec<_>>()),
                        None => m["content"].clone(),
                    };
                    json!({ "role": m["role"], "content": content })
                }).collect();
                let mut b = json!({ "model": self.model, "max_tokens": MOST, "stream": true, "messages": rest, "system": [{ "type": "text", "text": system, "cache_control": { "type": "ephemeral" } }] });
                if !plain {
                    b["output_config"] = json!({ "effort": "low" });
                    if self.model.contains("haiku") {
                        b["thinking"] = json!({ "type": "disabled" });
                    }
                }
                b
            }
        }
    }

    /// Ask, and give every whole line that is written to `line`.
    fn talk(&self, messages: &Value, stop: &AtomicBool, line: &mut dyn FnMut(&str) -> bool) -> Result<(), Fault> {
        let path = if self.tongue == Tongue::Messages { "messages" } else { "chat/completions" };
        let plain = self.plain.load(Ordering::Relaxed);
        match self.send(path, &self.body(messages, plain), stop, line) {
            Err(Fault::Said(400 | 422, _)) if !plain => {
                self.plain.store(true, Ordering::Relaxed);
                self.send(path, &self.body(messages, true), stop, line)
            }
            r => r,
        }
    }

    fn send(&self, path: &str, body: &Value, stop: &AtomicBool, line: &mut dyn FnMut(&str) -> bool) -> Result<(), Fault> {
        let (url, heads, body) = (format!("{}/{path}", self.base), self.heads(), body.to_string());
        let (to, from) = channel::<Result<Vec<u8>, Fault>>();
        // It waits on a thread of its own, so that "stop" is heard at once.
        std::thread::spawn(move || {
            let r = ask(&url, &heads, body.as_bytes(), &mut |b| to.send(Ok(b.to_vec())).is_ok());
            if let Err(e) = r {
                let _ = to.send(Err(e));
            }
        });
        let (mut raw, mut text) = (Vec::new(), String::new());
        let give = |l: &str, line: &mut dyn FnMut(&str) -> bool| {
            let l = clean(l);
            if self.tells && !l.is_empty() {
                println!("           | {l}");
            }
            l.is_empty() || line(l)
        };
        loop {
            if stop.load(Ordering::SeqCst) {
                return Err(Fault::Stopped);
            }
            match from.recv_timeout(Duration::from_millis(40)) {
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
                Ok(b) => raw.extend(b?),
            }
            while let Some(i) = raw.iter().position(|c| *c == b'\n') {
                let l: Vec<u8> = raw.drain(..=i).collect();
                match piece(&String::from_utf8_lossy(&l)) {
                    Some(Ok(t)) => text.push_str(&t),
                    Some(Err(e)) => return Err(Fault::Said(500, e)),
                    None => continue,
                }
                while let Some(i) = text.find('\n') {
                    let l: String = text.drain(..=i).collect();
                    if !give(&l, line) {
                        return Ok(());
                    }
                }
            }
        }
        give(&text, line);
        Ok(())
    }

    /// Does the key open the door, and is the model there? Costs nothing:
    /// only the list of the models is asked for.
    pub fn check(&self) -> Result<String, String> {
        let mut all = Vec::new();
        let r = ask(&format!("{}/models{}", self.base, if self.tongue == Tongue::Messages { "?limit=1000" } else { "" }), &self.heads(), b"", &mut |b| {
            all.extend_from_slice(b);
            all.len() < 8_000_000
        });
        match r {
            // Not everyone has such a list.
            Err(Fault::Said(404 | 405, _)) => return Ok(format!("{} answers. Whether the key is right shows with your first order.", self.name)),
            Err(e) => return Err(Company::words(&self.name, &self.model, &e)),
            Ok(()) => {}
        }
        let v: Value = serde_json::from_slice(&all).unwrap_or_default();
        let ids: Vec<&str> = v["data"].as_array().map(|a| a.iter().filter_map(|m| m["id"].as_str()).collect()).unwrap_or_default();
        let same = |id: &&str| id.trim_start_matches("models/").eq_ignore_ascii_case(&self.model);
        if ids.is_empty() || ids.iter().any(same) {
            return Ok(format!("{} is ready with {}", self.name, self.model));
        }
        // Names that begin alike help to find the right one.
        let head: String = self.model.chars().take_while(|c| c.is_alphabetic()).collect();
        let near: Vec<&str> = ids.iter().filter(|i| i.trim_start_matches("models/").to_lowercase().starts_with(&head.to_lowercase())).take(3).copied().collect();
        let near = if near.is_empty() { ids.into_iter().take(3).collect() } else { near };
        Err(format!("{} is not offered there, but for example {}", self.model, near.join(", ")))
    }
}

impl Mind for Company {
    fn name(&self) -> String {
        format!("{} · {}", self.name, self.model)
    }

    fn fits(&self, page: &Page) -> bool {
        page.text.len() < 160_000
    }

    fn think(&self, page: &Page, stop: &AtomicBool, line: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
        let mut user = vec![json!({ "type": "text", "text": format!("{}{}", page.text, held(&page.grammar)) })];
        if let Some(p) = &page.picture {
            user.push(json!({ "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{}", http::base64(p)) } }));
        }
        let messages = json!([{ "role": "system", "content": format!("{}{PLAIN}", page.rules) }, { "role": "user", "content": user }]);
        self.talk(&messages, stop, line).map_err(|e| Company::words(&self.name, &self.model, &e))
    }

    fn sense(&self, heard: &str, scene: &sense::Scene) -> Option<sense::Sense> {
        let mut m = sense::messages(heard, scene, false);
        if let Some(s) = m[0]["content"].as_str().map(|s| format!("{s}{PLAIN}")) {
            m[0]["content"] = json!(format!("{s}{}", held(&sense::grammar(scene))));
        }
        let mut all = String::new();
        self.talk(&m, &AtomicBool::new(false), &mut |l| {
            all.push_str(l);
            all.push('\n');
            true
        })
        .ok()?;
        sense::read(&all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_without_a_closed_line_is_only_this_computer() {
        assert_eq!(parts("https://a.example/v1/x"), Ok(("a.example".into(), 443, "/v1/x".into(), true)));
        assert_eq!(parts("http://127.0.0.1:1234/v1"), Ok(("127.0.0.1".into(), 1234, "/v1".into(), false)));
        for bad in ["http://a.example/v1", "ftp://a", "https://", "https://me@a.example", "http://localhost.example/v1", "http://127.0.0.1:x/"] {
            assert!(parts(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn pieces_of_both_tongues_and_lines_without_decoration() {
        assert_eq!(piece(r#"data: {"choices":[{"delta":{"content":"pre"}}]}"#), Some(Ok("pre".into())));
        assert_eq!(piece(r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"ss"}}"#), Some(Ok("ss".into())));
        assert_eq!(piece(r#"data: {"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hm"}}"#), None);
        assert_eq!(piece(r#"data: {"error":{"message":"full"}}"#), Some(Err("full".into())));
        assert_eq!(piece("data: [DONE]"), None);
        for (a, b) in [("```text", ""), ("- press \"A\"", "press \"A\""), ("2. type \"B\" \"1. x\"", "type \"B\" \"1. x\""), ("`done \"x\"`", "done \"x\""), ("press #3", "press #3")] {
            assert_eq!(clean(a), b);
        }
    }

    #[test]
    fn a_key_stays_in_its_line_and_out_of_what_is_told() {
        let c = Company::new("X", "https://a.example/v1/", Tongue::Messages, "claude-haiku-5-5", Secret("abc\r\nEvil: 1".into()));
        assert!(c.heads().ends_with("x-api-key: abcEvil:1\r\n") && c.heads().contains("2026-10-21"));
        assert!(!Company::words("X", "m", &Fault::Said(401, "wrong key abc".into())).contains("abc"));
        let m = json!([{ "role": "system", "content": "r" }, { "role": "user", "content": [{ "type": "text", "text": "t" }, { "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,QUJD" } }] }]);
        let b = c.body(&m, false);
        assert_eq!((b["system"][0]["text"].as_str(), b["messages"][0]["content"][1]["source"]["data"].as_str()), (Some("r"), Some("QUJD")));
        assert!(b["messages"].as_array().unwrap().len() == 1 && b.get("temperature").is_none() && c.body(&m, true).get("output_config").is_none());
    }
}
