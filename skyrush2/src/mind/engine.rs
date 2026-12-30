//! The engine that runs the models (llama-server, C++), started by this
//! program on a port and with a key of its own. Windows ends it when this
//! program ends, however that happens.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::http::{self, Ask};
use super::{Mind, Page, sense};

/// Longest plan, in tokens; a letter fits in it.
const LONGEST: u32 = 900;
/// What a picture takes.
const PICTURE: u32 = 740;
/// What a picture may take at most, with a little room around it.
const FINE: u32 = super::find::FINE / 1024 + 40;

#[derive(Debug, Clone, PartialEq)]
pub struct Files {
    pub name: String,
    pub model: PathBuf,
    pub sees: PathBuf,
}

/// Free megabytes each needs, best first; measured on the owner's 8 GB card.
const SETUPS: [(&str, u32, u32); 6] = [
    ("qwen3-vl:8b-instruct", 7700, 10240),
    ("qwen3-vl:8b-instruct", 7500, 9216),
    ("qwen3-vl:8b-instruct", 7400, 8192),
    ("qwen3-vl:8b-instruct", 7100, 6144),
    ("qwen3-vl:4b-instruct", 5100, 8192),
    ("qwen3-vl:4b-instruct", 4400, 6144),
];

/// The files of a model that Ollama downloaded.
pub fn files(name: &str, home: &Path) -> Option<Files> {
    let (model, tag) = name.split_once(':')?;
    let m = std::fs::read(home.join("manifests/registry.ollama.ai/library").join(model).join(tag)).ok()?;
    let m: Value = serde_json::from_slice(&m).ok()?;
    let layer = |kind: &str| {
        let l = m["layers"].as_array()?.iter().find(|l| l["mediaType"].as_str().is_some_and(|t| t.ends_with(kind)))?;
        let p = home.join("blobs").join(l["digest"].as_str()?.replace(':', "-"));
        (p.metadata().ok()?.len() == l["size"].as_u64()?).then_some(p)
    };
    Some(Files { name: name.into(), model: layer("image.model")?, sees: layer("image.projector")? })
}

pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default()
}

pub fn ollama() -> PathBuf {
    std::env::var_os("OLLAMA_MODELS").map(PathBuf::from).unwrap_or_else(|| home().join(".ollama/models"))
}

/// Beside the program, or in the folder of the project it was built in.
pub fn program() -> Option<PathBuf> {
    let named = std::env::var_os("SKYRUSH_ENGINE").map(PathBuf::from).filter(|p| p.is_file());
    let exe = std::env::current_exe().ok()?;
    named.or_else(|| exe.ancestors().skip(1).take(6).map(|d| d.join("models/engine/llama-server.exe")).find(|p| p.is_file()))
}

/// Free memory of the graphics card in MB, from NVIDIA's own library.
pub fn card() -> Option<u32> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{h, s};
    // SAFETY: the documented signatures of nvml.dll, from System32.
    unsafe {
        let lib = LoadLibraryW(h!("nvml.dll")).ok()?;
        let init: extern "C" fn() -> i32 = std::mem::transmute(GetProcAddress(lib, s!("nvmlInit_v2"))?);
        let get: extern "C" fn(u32, *mut usize) -> i32 = std::mem::transmute(GetProcAddress(lib, s!("nvmlDeviceGetHandleByIndex_v2"))?);
        let mem: extern "C" fn(usize, *mut [u64; 3]) -> i32 = std::mem::transmute(GetProcAddress(lib, s!("nvmlDeviceGetMemoryInfo"))?);
        let (mut card, mut m) = (0usize, [0u64; 3]);
        (init() == 0 && get(0, &mut card) == 0 && mem(card, &mut m) == 0).then(|| (m[1] >> 20) as u32)
    }
}

/// `size`: "8b", "4b" or nothing for the best.
pub fn choose(free: u32, size: &str, find: impl Fn(&str) -> Option<Files>) -> Option<(Files, u32)> {
    SETUPS.iter().filter(|s| free >= s.1 && s.0.contains(size)).find_map(|s| Some((find(s.0)?, s.2)))
}

/// A child that Windows ends together with this program.
pub struct Kept {
    child: Child,
    _job: windows::Win32::Foundation::HANDLE,
}

// SAFETY: a job handle can be used from every thread.
unsafe impl Send for Kept {}

impl Kept {
    pub fn start(mut c: Command) -> Result<Kept, String> {
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::process::CommandExt;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::*;
        const NO_WINDOW: u32 = 0x0800_0000;
        let mut child = (c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(NO_WINDOW))
            .spawn()
            .map_err(|e| format!("the engine does not start: {e}"))?;
        // SAFETY: plain calls with a structure of the right size.
        let job = unsafe {
            let info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
                BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION { LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, ..Default::default() },
                ..Default::default()
            };
            CreateJobObjectW(None, None).and_then(|job| {
                SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32)?;
                AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()))?;
                Ok(job)
            })
        };
        match job {
            Ok(job) => Ok(Kept { child, _job: job }),
            Err(e) => {
                let _ = child.kill(); // it must never stay behind with the card's memory
                Err(format!("the engine cannot be kept: {e}"))
            }
        }
    }
    pub fn runs(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = self.child.kill();
        // Only then is its memory free for the next one.
        let _ = self.child.wait();
    }
}

pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(0)
}

/// A key nobody else on this computer knows.
pub fn new_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let part = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", part(), part())
}

/// Until the server says that its model is read.
pub fn up(port: u16, key: &str, kept: &Mutex<Kept>, longest: Duration) -> Result<(), String> {
    let (began, no) = (Instant::now(), AtomicBool::new(false));
    while began.elapsed() < longest {
        if !kept.lock().map(|mut k| k.runs()).unwrap_or(false) {
            return Err("the engine ended while it read the model".into());
        }
        if http::whole(&Ask { port, key, path: "/health", kind: "", body: b"" }, &no).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    Err("the engine takes too long to read the model".into())
}

/// Tokens of the shared memory that belong to the understanding: its page,
/// what is told of the screen, and the answer. A small memory gets the page
/// with fewer examples.
pub const SENSE: u32 = 4250;
pub const SENSE_SLIM: u32 = 2900;

pub struct Engine {
    pub name: String,
    pub room: u32,
    /// Print how long each thought took (trials only).
    pub tells: bool,
    port: u16,
    key: String,
    kept: Mutex<Kept>,
    /// Tokens the last page was over what the count said.
    over: AtomicU32,
}

impl Engine {
    pub fn start() -> Result<Engine, String> {
        let exe = program().ok_or("the engine (models/engine/llama-server.exe) is missing")?;
        // What ended a moment ago gives its memory back a little later.
        let (size, began) = (crate::settings::now().local, Instant::now());
        let find = |n: &str| files(n, &ollama());
        let best = choose(u32::MAX, &size, find).map(|b| (b.0.name, b.1));
        let (free, chosen) = loop {
            let free = card().ok_or("no NVIDIA card was found")?;
            let c = choose(free, &size, find);
            if c.as_ref().map(|c| (c.0.name.clone(), c.1)) == best || began.elapsed() > Duration::from_millis(3500) {
                break (free, c);
            }
            std::thread::sleep(Duration::from_millis(300));
        };
        let (f, room) = chosen.ok_or(format!("no model fits: {free} MB of the graphics card are free. Close a game or another AI program, or choose another mind in the settings."))?;
        let (port, key) = (free_port(), new_key());
        let mut c = Command::new(&exe);
        c.arg("--model").arg(&f.model).arg("--mmproj").arg(&f.sees);
        c.args(["--host", "127.0.0.1", "--no-webui", "--offline", "-ngl", "99", "-np", "2", "--kv-unified", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0"]);
        c.args(["-b", "1024", "-ub", "1024", "--no-jinja", "--chat-template", "chatml", "--image-max-tokens", &FINE.to_string()]);
        c.args(["--cache-ram", "0", "--port", &port.to_string(), "-c", &room.to_string()]);
        c.env("LLAMA_API_KEY", &key);
        let kept = Mutex::new(Kept::start(c)?);
        Ok(Engine { name: f.name, room, tells: false, port, key, kept, over: AtomicU32::new(0) })
    }

    pub fn ready(&self) -> Result<(), String> {
        up(self.port, &self.key, &self.kept, Duration::from_secs(120))
    }

    fn post(&self, path: &str, body: &Value, stop: &AtomicBool, got: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), String> {
        let body = body.to_string();
        http::ask(&Ask { port: self.port, key: &self.key, path, kind: "application/json", body: body.as_bytes() }, stop, got)
    }

    /// Where it can be asked, and with which key; for trials.
    pub fn door(&self) -> (u16, &str) {
        (self.port, &self.key)
    }

    pub fn tokens(&self, text: &str) -> u32 {
        let mut out = Vec::new();
        let sent = self.post("/tokenize", &json!({ "content": text }), &AtomicBool::new(false), &mut |b| {
            out.extend_from_slice(b);
            true
        });
        let n = sent.ok().and_then(|_| serde_json::from_slice::<Value>(&out).ok()?["tokens"].as_array().map(|a| a.len() as u32));
        n.unwrap_or(text.len() as u32 / 2)
    }

    pub fn slim(&self) -> bool {
        self.room < 8000
    }

    /// How many tokens a page may have beside the rules, a picture and the plan.
    pub fn left(&self, rules: &str, picture: bool) -> u32 {
        let sense = if self.slim() { SENSE_SLIM } else { SENSE };
        let taken = self.tokens(rules) + LONGEST + 60 + sense + if picture { PICTURE } else { 0 } + self.over.load(Ordering::Relaxed);
        self.room.saturating_sub(taken).max(500)
    }

    /// Read the rules once, so that the first task begins at once.
    pub fn warm(&self, rules: &str) {
        let page = Page { rules: rules.into(), text: "Window in front:".into(), ..Default::default() };
        let _ = self.think(&page, &AtomicBool::new(false), &mut |_| false);
    }
}

/// The text in one "data: {...}" line of the stream.
fn piece(line: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(line.strip_prefix(b"data: ")?).ok()?;
    v["choices"][0]["delta"]["content"].as_str().map(String::from)
}

/// The engine's own times, in the last line of a stream.
fn times(line: &[u8]) {
    let Some(v) = line.strip_prefix(b"data: ").and_then(|l| serde_json::from_slice::<Value>(l).ok()) else { return };
    let t = &v["timings"];
    if t.is_object() {
        println!("           read {} (+{} known) in {} ms, wrote {} in {} ms", t["prompt_n"], t["cache_n"], t["prompt_ms"].as_f64().unwrap_or(0.0) as u32, t["predicted_n"], t["predicted_ms"].as_f64().unwrap_or(0.0) as u32);
    }
}

impl Mind for Engine {
    fn name(&self) -> String {
        format!("{} with {} tokens", self.name, self.room)
    }

    fn alive(&self) -> bool {
        self.kept.lock().unwrap().runs()
    }

    fn fits(&self, page: &Page) -> bool {
        self.tokens(&page.text) <= self.left(&page.rules, page.picture.is_some())
    }

    fn sense(&self, heard: &str, scene: &sense::Scene) -> Option<sense::Sense> {
        let body = json!({
            "messages": sense::messages(heard, scene, self.slim()), "grammar": sense::grammar(scene), "id_slot": 1,
            "max_tokens": 220, "temperature": 0, "cache_prompt": true,
        });
        let mut out = Vec::new();
        self.post("/v1/chat/completions", &body, &AtomicBool::new(false), &mut |b| {
            out.extend_from_slice(b);
            true
        })
        .ok()?;
        let v: Value = serde_json::from_slice(&out).ok()?;
        sense::read(v["choices"][0]["message"]["content"].as_str()?)
    }

    fn think(&self, page: &Page, stop: &AtomicBool, line: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
        let mut user = vec![json!({ "type": "text", "text": page.text })];
        if let Some(p) = &page.picture {
            user.push(json!({ "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{}", http::base64(p)) } }));
        }
        let mut messages = vec![json!({ "role": "system", "content": page.rules }), json!({ "role": "user", "content": user })];
        // A question about a picture alone: the picture first, as it learned it.
        if page.rules.is_empty() {
            messages.remove(0);
            messages[0]["content"].as_array_mut().unwrap().reverse();
        }
        let mut body = json!({
            "messages": messages,
            // Only what is drawn may come out differently.
            "max_tokens": if page.most > 0 { page.most } else { LONGEST }, "temperature": if page.most > 0 && page.picture.is_none() { 0.35 } else { 0.0 }, "seed": 7, "id_slot": 0, "stream": true, "cache_prompt": true, "timings_per_token": false,
        });
        if !page.grammar.is_empty() && std::env::var_os("SKY_FREE").is_none() {
            body["grammar"] = json!(page.grammar);
        }
        let (mut raw, mut said, mut end) = (Vec::<u8>::new(), String::new(), false);
        let r = self.post("/v1/chat/completions", &body, stop, &mut |b| {
            raw.extend_from_slice(b);
            while let Some(i) = raw.iter().position(|c| *c == b'\n') {
                let l: Vec<u8> = raw.drain(..=i).collect();
                if self.tells {
                    times(l.trim_ascii_end());
                }
                let Some(t) = piece(l.trim_ascii_end()) else { continue };
                said.push_str(&t);
                while let Some(i) = said.find('\n') {
                    let whole: String = said.drain(..=i).collect();
                    if self.tells {
                        println!("           | {}", whole.trim());
                    }
                    if !whole.trim().is_empty() && !line(whole.trim()) {
                        end = true;
                        return false;
                    }
                }
            }
            true
        });
        if let Err(e) = &r
            && e.contains("exceeds the available context")
        {
            self.over.fetch_add(300, Ordering::Relaxed);
        }
        r?;
        if !end && !said.trim().is_empty() {
            line(said.trim());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_model_that_fits() {
        let all = |n: &str| Some(Files { name: n.into(), model: "m".into(), sees: "s".into() });
        assert_eq!(choose(7900, "", all).unwrap().1, 10240);
        assert_eq!(choose(7100, "", all).unwrap(), (all("qwen3-vl:8b-instruct").unwrap(), 6144));
        assert_eq!(choose(5500, "", all).unwrap().0.name, "qwen3-vl:4b-instruct");
        assert_eq!(choose(7900, "4b", all).unwrap().0.name, "qwen3-vl:4b-instruct");
        assert!(choose(5500, "8b", all).is_none() && choose(2000, "", all).is_none() && choose(7900, "", |_| None).is_none());
    }

    #[test]
    fn words_of_a_stream() {
        assert_eq!(piece(br#"data: {"choices":[{"delta":{"content":"pre"}}]}"#).as_deref(), Some("pre"));
        assert_eq!(piece(b"data: [DONE]"), None);
    }
}
