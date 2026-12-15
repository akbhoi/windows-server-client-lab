//! The phone website, served by the Lab Manager service on `127.0.0.1:8470`.
//!
//! Only `cloudflared` on the server itself can reach that address; Cloudflare Tunnel brings the
//! teacher's requests there after Cloudflare Access signed them in. Every request is checked
//! again here (`phone_auth`): a signed Access pass for this application and an email address
//! on the list. Requests that change something also need the page's own header and, when the
//! browser sends one, the page's own origin, so another website cannot make the teacher's
//! browser send them.
//!
//! The phone can do only a fixed list of daily actions ([`Action`]); nothing it sends becomes
//! part of a command except values that were checked against the lab's own lists (PC names,
//! program folders) or fixed choices. Changes run under the same task lock as the window, one
//! at a time, through the same scripts. Each one is written to the activity log with the
//! teacher's email address. Student names never leave the server: seats show class and roll.

use crate::client_link::{self, ActivityKind};
use crate::config::{self, AllowedPrograms, LabConfig};
use crate::exam::{self, ExamMode};
use crate::phone::{self, PhoneSettings};
use crate::phone_auth::{self, KeyCache, Refused};
use crate::practical::{self, PracticalDef, PracticalStatus};
use crate::runner::ps_quote;
use crate::schedule::Schedules;
use crate::service::{self, note};
use crate::wizard::SetupProgress;
use crate::PcStatus;
use chrono::{Local, NaiveDateTime};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

const INDEX_HTML: &str = include_str!("phone_site/index.html");
const APP_JS: &str = include_str!("phone_site/app.js");
const APP_CSS: &str = include_str!("phone_site/app.css");

/// The largest action request (JSON).
const MAX_JSON: usize = 16 * 1024;
/// The largest starting file a phone may upload.
pub const MAX_UPLOAD: usize = 20 * 1024 * 1024;
/// How long a change waits for the window to finish its own task.
const LOCK_WAIT: Duration = Duration::from_secs(20);
/// The header the phone page sends with every change.
const PAGE_HEADER: &str = "X-Lab-Phone";
/// The words typed on the phone for the two biggest switches.
pub const TYPED_EXAM: &str = "EXAM";
pub const TYPED_OFF: &str = "OFF";

/// What the phone may ask for.
#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(tag = "Action", rename_all = "PascalCase")]
pub enum Action {
    /// Read which PCs are on (only reads).
    RefreshPcs,
    #[serde(rename_all = "PascalCase")]
    Pcs {
        r#do: PcDo,
        /// Empty: all lab PCs.
        #[serde(default)]
        pcs: Vec<String>,
    },
    #[serde(rename_all = "PascalCase")]
    PracticalStart {
        title: String,
        /// The kind of blank file, or the extension of the uploaded starting file.
        extension: String,
        /// The uploaded starting file's name, or empty for a blank file.
        #[serde(default)]
        upload: String,
        #[serde(default)]
        pcs: Vec<String>,
        #[serde(default)]
        ends_at: String,
    },
    /// End the running practical or exam now (the service collects the work).
    End,
    CollectAgain,
    /// Close an ended practical or exam (its collected work stays on the server).
    Close,
    #[serde(rename_all = "PascalCase")]
    ExamModeOn {
        programs: Vec<String>,
        typed: String,
    },
    ExamModeOff,
    #[serde(rename_all = "PascalCase")]
    Filter {
        mode: String,
        #[serde(default)]
        typed: String,
    },
    UpdatesNow,
    #[serde(rename_all = "PascalCase")]
    Backup {
        password: String,
        again: String,
    },
    /// The panic button: phone access off until it is turned on again at the server.
    PhoneOff,
}

#[derive(Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
pub enum PcDo {
    PowerOn,
    Restart,
    PowerOff,
    SignOut,
    Lock,
}

impl PcDo {
    fn title(self) -> &'static str {
        match self {
            PcDo::PowerOn => "Power on PCs",
            PcDo::Restart => "Restart PCs",
            PcDo::PowerOff => "Shut down PCs",
            PcDo::SignOut => "Sign out PCs",
            PcDo::Lock => "Lock PCs",
        }
    }
}

/// What runs after a job's script finished without an error.
#[derive(Debug)]
enum After {
    Nothing,
    Filter(&'static str),
    ExamMode(bool),
    Backup { staging: PathBuf, password: String },
}

/// The last change started from the phone, as the page shows it.
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "PascalCase")]
pub struct JobView {
    pub title: String,
    pub by: String,
    pub started: String,
    pub running: bool,
    pub ok: bool,
    pub text: String,
}

#[derive(Default)]
struct PcsView {
    list: Vec<PcStatus>,
    refreshed: Option<NaiveDateTime>,
    refreshing: bool,
    error: String,
}

/// Everything the request threads share.
#[derive(Default)]
pub struct Shared {
    settings: PhoneSettings,
    settings_stamp: Option<SystemTime>,
    keys: KeyCache,
    job: Option<JobView>,
    pcs: PcsView,
    /// The name of the starting file uploaded last (in `uploads_dir`).
    upload: String,
}

fn lock(shared: &Arc<Mutex<Shared>>) -> MutexGuard<'_, Shared> {
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn uploads_dir() -> PathBuf {
    config::app_data_dir().join("PhoneUploads")
}

/// Starts the listener. It stops when `stop` is set.
pub fn start(stop: Arc<AtomicBool>) -> Result<Vec<JoinHandle<()>>, String> {
    let server = tiny_http::Server::http(("127.0.0.1", phone::PORT))
        .map_err(|e| format!("cannot listen on 127.0.0.1:{}: {e}", phone::PORT))?;
    let shared = Arc::new(Mutex::new(Shared::default()));
    let thread = std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            match server.recv_timeout(Duration::from_millis(500)) {
                Ok(Some(request)) => {
                    // Each request on its own thread: a key fetch or an upload never holds up the rest.
                    let shared = shared.clone();
                    std::thread::spawn(move || answer(request, &shared));
                }
                Ok(None) => {}
                Err(e) => {
                    note(&format!("Phone access listener: {e}"));
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
    });
    Ok(vec![thread])
}

/// The parts of a request the checks and routes look at.
pub struct Incoming {
    pub method: String,
    pub path: String,
    pub query: String,
    pub pass: String,
    pub page_header: bool,
    pub origin: Option<String>,
}

impl Incoming {
    fn of(request: &tiny_http::Request) -> Self {
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str().to_string())
        };
        let (path, query) = match request.url().split_once('?') {
            Some((p, q)) => (p.to_string(), q.to_string()),
            None => (request.url().to_string(), String::new()),
        };
        Incoming {
            method: request.method().as_str().to_ascii_uppercase(),
            path,
            query,
            pass: header(phone_auth::HEADER).unwrap_or_default(),
            page_header: header(PAGE_HEADER).is_some_and(|v| v == "1"),
            origin: header("Origin"),
        }
    }
}

/// An answer before it is turned into a `tiny_http` response.
#[derive(Debug)]
pub enum Reply {
    Text(u16, String),
    Json(u16, String),
    Static(&'static str, &'static str),
    File(PathBuf, String),
}

fn json_reply<T: Serialize>(value: &T) -> Reply {
    match serde_json::to_string(value) {
        Ok(json) => Reply::Json(200, json),
        Err(e) => Reply::Text(500, format!("answer not made: {e}")),
    }
}

fn message(code: u16, text: &str) -> Reply {
    #[derive(Serialize)]
    #[serde(rename_all = "PascalCase")]
    struct Msg<'a> {
        message: &'a str,
    }
    match serde_json::to_string(&Msg { message: text }) {
        Ok(json) => Reply::Json(code, json),
        Err(_) => Reply::Text(code, text.to_string()),
    }
}

fn answer(mut request: tiny_http::Request, shared: &Arc<Mutex<Shared>>) {
    let incoming = Incoming::of(&request);
    let reply = match authorize(shared, &incoming) {
        Err(reply) => reply,
        Ok((email, settings)) => {
            let limit = if incoming.path == "/api/upload" {
                MAX_UPLOAD
            } else {
                MAX_JSON
            };
            let mut body = Vec::new();
            let read = request
                .as_reader()
                .take((limit + 1) as u64)
                .read_to_end(&mut body);
            if read.is_err() {
                message(400, "The request could not be read.")
            } else if body.len() > limit {
                message(413, "That is too large.")
            } else {
                route(shared, &settings, &email, &incoming, &body)
            }
        }
    };
    send(request, reply);
}

fn send(request: tiny_http::Request, reply: Reply) {
    let header = |name: &str, value: &str| {
        tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes())
            .expect("fixed header names and values are valid")
    };
    let common = [
        header("Cache-Control", "no-store"),
        header("X-Content-Type-Options", "nosniff"),
        header("Referrer-Policy", "no-referrer"),
        header("X-Frame-Options", "DENY"),
        header(
            "Content-Security-Policy",
            "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ),
    ];
    // The phone may have gone away; nothing to do about that here.
    let _ = match reply {
        Reply::Text(code, text) => {
            let mut r = tiny_http::Response::from_string(text).with_status_code(code);
            r.add_header(header("Content-Type", "text/plain; charset=utf-8"));
            common.into_iter().for_each(|h| r.add_header(h));
            request.respond(r)
        }
        Reply::Json(code, json) => {
            let mut r = tiny_http::Response::from_string(json).with_status_code(code);
            r.add_header(header("Content-Type", "application/json; charset=utf-8"));
            common.into_iter().for_each(|h| r.add_header(h));
            request.respond(r)
        }
        Reply::Static(kind, text) => {
            let mut r = tiny_http::Response::from_string(text);
            r.add_header(header("Content-Type", kind));
            common.into_iter().for_each(|h| r.add_header(h));
            request.respond(r)
        }
        Reply::File(path, name) => match std::fs::File::open(&path) {
            Ok(file) => {
                let mut r = tiny_http::Response::from_file(file);
                r.add_header(header("Content-Type", "application/octet-stream"));
                r.add_header(header(
                    "Content-Disposition",
                    &format!("attachment; filename=\"{name}\""),
                ));
                common.into_iter().for_each(|h| r.add_header(h));
                request.respond(r)
            }
            Err(e) => request.respond(
                tiny_http::Response::from_string(format!("cannot open the file: {e}"))
                    .with_status_code(500),
            ),
        },
    };
}

/// Phone access on, a valid Access pass for a listed email, and for changes the page's own
/// header and origin. Returns the email and the settings in force.
fn authorize(
    shared: &Arc<Mutex<Shared>>,
    incoming: &Incoming,
) -> Result<(String, PhoneSettings), Reply> {
    let mut s = lock(shared);
    reload_settings(&mut s);
    if !s.settings.enabled {
        return Err(Reply::Text(
            503,
            "Phone access is off. It can be turned on only in Lab Manager on the server.".into(),
        ));
    }
    let settings = s.settings.clone();
    let checked = s.keys.check(&settings, &incoming.pass, fetch_keys);
    drop(s);
    let email = match checked {
        Ok(email) => email,
        Err(refused) => {
            if !matches!(refused, Refused::Missing) {
                note(&format!("Phone access refused: {refused:?}"));
            }
            return Err(Reply::Text(403, refused.public_text().into()));
        }
    };
    if incoming.method != "GET" {
        if !incoming.page_header {
            return Err(message(403, "Use the Lab Manager phone page."));
        }
        let own = format!("https://{}", settings.hostname);
        if incoming
            .origin
            .as_deref()
            .is_some_and(|o| !o.eq_ignore_ascii_case(&own))
        {
            return Err(message(403, "Use the Lab Manager phone page."));
        }
    }
    Ok((email, settings))
}

fn reload_settings(s: &mut Shared) {
    let stamp = std::fs::metadata(PhoneSettings::path())
        .and_then(|m| m.modified())
        .ok();
    if stamp == s.settings_stamp && s.settings_stamp.is_some() {
        return;
    }
    s.settings_stamp = stamp;
    s.settings = PhoneSettings::load().unwrap_or_else(|e| {
        note(&format!(
            "Phone access settings not read ({e}); phone access stays off."
        ));
        PhoneSettings::default()
    });
}

fn fetch_keys(settings: &PhoneSettings) -> Result<jsonwebtoken::jwk::JwkSet, String> {
    let output =
        service::run_script_capture("Phone access keys", &phone_auth::fetch_keys_body(settings))?;
    phone_auth::parse_keys(&output)
}

fn route(
    shared: &Arc<Mutex<Shared>>,
    settings: &PhoneSettings,
    email: &str,
    incoming: &Incoming,
    body: &[u8],
) -> Reply {
    match (incoming.method.as_str(), incoming.path.as_str()) {
        ("GET", "/") => Reply::Static("text/html; charset=utf-8", INDEX_HTML),
        ("GET", "/app.js") => Reply::Static("text/javascript; charset=utf-8", APP_JS),
        ("GET", "/app.css") => Reply::Static("text/css; charset=utf-8", APP_CSS),
        ("GET", "/api/state") => match state(shared, email) {
            Ok(state) => json_reply(&state),
            Err(e) => message(500, &e),
        },
        ("GET", "/api/backup") => backup_file(&incoming.query),
        ("POST", "/api/upload") => upload(shared, &incoming.query, body),
        ("POST", "/api/action") => match serde_json::from_slice::<Action>(body) {
            Ok(action) => match act(shared, settings, email, action) {
                Ok(text) => message(200, &text),
                Err(e) => message(409, &e),
            },
            Err(_) => message(400, "Unknown request."),
        },
        _ => Reply::Text(404, "Not found.".into()),
    }
}

// ------------------------------------------------------------------------------ State

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct State {
    me: String,
    server: String,
    now: String,
    job: Option<JobView>,
    pcs: Vec<PcView>,
    all_pcs: Vec<String>,
    pcs_refreshed: String,
    pcs_refreshing: bool,
    pcs_error: String,
    activity: Option<ActivityView>,
    exam_mode: Option<ExamModeView>,
    program_choices: Vec<Choice>,
    filter: String,
    updates: String,
    backups: Vec<BackupView>,
    extensions: Vec<&'static str>,
    service_note: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct PcView {
    name: String,
    on: bool,
    problem: bool,
    update: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct ActivityView {
    kind: &'static str,
    title: String,
    started: String,
    ends_at: String,
    over: bool,
    seats: Vec<SeatView>,
    checked_in: usize,
    handed_in: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct SeatView {
    pc: String,
    /// Class and roll number ("9 A-23"), never the name.
    who: String,
    state: &'static str,
    text: String,
    plan: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct ExamModeView {
    since: String,
    applied: bool,
    programs: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Choice {
    folder: String,
    label: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct BackupView {
    name: String,
    size: String,
}

fn hm(at: Option<NaiveDateTime>) -> String {
    at.map(|t| t.format("%d %b %H:%M").to_string())
        .unwrap_or_default()
}

fn state(shared: &Arc<Mutex<Shared>>, email: &str) -> Result<State, String> {
    let (cfg, _) = LabConfig::load_or_default()?;
    let now = Local::now().naive_local();
    let progress = SetupProgress::load_from(&SetupProgress::path())?.unwrap_or_default();
    let programs = load_programs(&cfg);
    let exam_mode = ExamMode::load()?;
    let def = PracticalDef::load()?;
    let status = PracticalStatus::load()?;
    let activity = def.map(|d| activity_view(&d, &status, now));
    let schedule = Schedules::load()?.updates;
    let updates = if schedule.enabled {
        match schedule.next_after(now) {
            Some(next) => format!(
                "Monthly updates on. Next: {}",
                next.format("%a %d %b %H:%M")
            ),
            None => "Monthly updates on.".into(),
        }
    } else {
        "Monthly updates are off (set them on the Updates page at the server).".into()
    };
    let dir = crate::backup::backups_dir(&cfg);
    let backups = crate::backup::list(&dir)
        .into_iter()
        .take(crate::backup::KEEP)
        .filter_map(|(path, size, _)| {
            Some(BackupView {
                name: path.file_name()?.to_string_lossy().into_owned(),
                size: format!("{:.1} MB", size as f64 / 1_048_576.0),
            })
        })
        .collect();
    let s = lock(shared);
    Ok(State {
        me: email.to_string(),
        server: cfg.server_name.clone(),
        now: now.format("%H:%M").to_string(),
        job: s.job.clone(),
        pcs: s
            .pcs
            .list
            .iter()
            .map(|p| PcView {
                name: p.name.clone(),
                on: p.online,
                problem: crate::tabs::pcs::pc_has_error(p),
                update: p.update_log.clone(),
            })
            .collect(),
        all_pcs: cfg.pc_names(),
        pcs_refreshed: hm(s.pcs.refreshed),
        pcs_refreshing: s.pcs.refreshing,
        pcs_error: s.pcs.error.clone(),
        activity,
        exam_mode: exam_mode.map(|m| ExamModeView {
            since: hm(m.started),
            applied: m.applied,
            programs: m.programs,
        }),
        program_choices: programs
            .as_ref()
            .map(exam::program_choices)
            .unwrap_or_default()
            .into_iter()
            .map(|folder| Choice {
                label: crate::exam_page::folder_label(&folder),
                folder,
            })
            .collect(),
        filter: if progress.web_filter_mode.is_empty() {
            "AllowList".into()
        } else {
            progress.web_filter_mode.clone()
        },
        updates,
        backups,
        extensions: client_link::EXTENSIONS.to_vec(),
        service_note: String::new(),
    })
}

fn load_programs(cfg: &LabConfig) -> Option<AllowedPrograms> {
    config::load_json(&cfg.config_dir().join("allowed-programs.json")).ok()
}

fn activity_view(def: &PracticalDef, status: &PracticalStatus, now: NaiveDateTime) -> ActivityView {
    let over = def.is_over(now);
    let (cfg, _) = LabConfig::load_or_default().unwrap_or_default();
    let mut seats = Vec::new();
    let (mut checked_in, mut handed_in) = (0, 0);
    for pc in cfg.pc_names().into_iter().filter(|pc| def.takes_part(pc)) {
        let seat = (status.id == def.id)
            .then(|| status.seats.get(&pc))
            .flatten();
        let (tile, text) = crate::practical_page::seat_view(seat, over, now);
        let check_in = seat.and_then(|s| s.check_in.as_ref());
        if check_in.is_some() {
            checked_in += 1;
        }
        let state = match tile {
            crate::kit::PcState::On => "on",
            crate::kit::PcState::Off | crate::kit::PcState::Unavailable => "off",
            crate::kit::PcState::Problem => "problem",
            crate::kit::PcState::HandedIn => {
                handed_in += 1;
                "in"
            }
        };
        seats.push(SeatView {
            who: check_in
                .map(|c| format!("{}-{}", c.section, c.roll))
                .unwrap_or_default(),
            plan: def.plan_mismatch(&pc, check_in).unwrap_or_default(),
            pc,
            state,
            text,
        });
    }
    ActivityView {
        kind: if def.is_exam() { "Exam" } else { "Practical" },
        title: def.title.clone(),
        started: hm(def.started),
        ends_at: def.ends_at.clone(),
        over,
        seats,
        checked_in,
        handed_in,
    }
}

// ------------------------------------------------------------------------------ Files

/// A file name as the phone may give it: letters, digits, spaces, `.`, `_`, `-`, one of the
/// practical extensions, at most 80 characters.
pub fn clean_upload_name(name: &str) -> Option<String> {
    let name = name.trim();
    let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    let ok = !name.is_empty()
        && name.len() <= 80
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c))
        && client_link::is_extension(&ext);
    ok.then(|| name.to_string())
}

/// `%20` and `+` in a query value.
pub fn decode_query_value(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 2;
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| decode_query_value(v)).flatten()
    })
}

fn upload(shared: &Arc<Mutex<Shared>>, query: &str, body: &[u8]) -> Reply {
    let Some(name) = query_value(query, "name").and_then(|n| clean_upload_name(&n)) else {
        return message(
            400,
            "The starting file must be a .docx, .xlsx, .pptx, .odt, .ods, .odp, .txt, .java or .py \
             file with a plain name.",
        );
    };
    if body.is_empty() {
        return message(400, "The file is empty.");
    }
    let dir = uploads_dir();
    let result = (|| {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        std::fs::write(dir.join(&name), body).map_err(|e| format!("cannot save the file: {e}"))?;
        remove_other_uploads(&dir, &name);
        Ok::<(), String>(())
    })();
    match result {
        Ok(()) => {
            lock(shared).upload = name.clone();
            message(200, &name)
        }
        Err(e) => message(500, &e),
    }
}

/// Deletes earlier uploads, keeping `keep`: only the last upload can start a practical. A file
/// that cannot be deleted now (being copied for a practical) goes at the next upload.
fn remove_other_uploads(dir: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy() != keep {
            if let Err(e) = std::fs::remove_file(entry.path()) {
                note(&format!(
                    "Phone: could not delete the earlier upload {}: {e}",
                    entry.path().display()
                ));
            }
        }
    }
}

fn backup_file(query: &str) -> Reply {
    let Ok((cfg, _)) = LabConfig::load_or_default() else {
        return message(500, "The lab settings could not be read.");
    };
    let Some(wanted) = query_value(query, "name") else {
        return message(400, "Which backup?");
    };
    let dir = crate::backup::backups_dir(&cfg);
    // Only a file that is in the backup list: never a path the phone made up.
    crate::backup::list(&dir)
        .into_iter()
        .find(|(path, _, _)| {
            path.file_name()
                .is_some_and(|n| n.to_string_lossy() == wanted)
        })
        .map_or_else(
            || message(404, "That backup is not on the server."),
            |(path, _, _)| Reply::File(path, wanted),
        )
}

// ------------------------------------------------------------------------------ Actions

/// Checks the PC names against the lab's list; empty means all.
pub fn checked_pcs(cfg: &LabConfig, pcs: &[String]) -> Result<Vec<String>, String> {
    let all = cfg.pc_names();
    if pcs.is_empty() {
        return Ok(all);
    }
    pcs.iter()
        .map(|pc| {
            all.iter()
                .find(|known| known.eq_ignore_ascii_case(pc))
                .cloned()
                .ok_or_else(|| format!("{pc} is not a lab PC."))
        })
        .collect()
}

fn names_list(names: &[String]) -> String {
    names
        .iter()
        .map(|n| ps_quote(n))
        .collect::<Vec<_>>()
        .join(",")
}

/// The script body of a PC action.
pub fn pc_body(cfg: &LabConfig, what: PcDo, pcs: &[String]) -> String {
    match what {
        PcDo::PowerOn => format!(
            "& {} -ComputerName {}",
            ps_quote(&cfg.script("Start-LabPCs.ps1")),
            names_list(pcs)
        ),
        _ => format!(
            "& {} -Action {} -ComputerName {}",
            ps_quote(&cfg.script("Invoke-LabPcAction.ps1")),
            match what {
                PcDo::Restart => "Restart",
                PcDo::PowerOff => "PowerOff",
                PcDo::SignOut => "SignOut",
                _ => "Lock",
            },
            names_list(pcs)
        ),
    }
}

/// The web filter mode and the Edge step that goes with it.
pub fn filter_body(cfg: &LabConfig, mode: &str) -> Result<(&'static str, String), String> {
    let (mode, edge) = match mode {
        "AllowList" => ("AllowList", "EdgeAllowList"),
        "BlockList" => ("BlockList", "EdgeOpen"),
        "Off" => ("Off", "EdgeOpen"),
        _ => return Err("Unknown web filter mode.".into()),
    };
    Ok((
        mode,
        format!(
            "& {} -Mode {mode}\n& {} -Step {edge}",
            ps_quote(&cfg.script("Set-LabWebFilter.ps1")),
            ps_quote(&cfg.script("Invoke-LabSetup.ps1"))
        ),
    ))
}

fn act(
    shared: &Arc<Mutex<Shared>>,
    settings: &PhoneSettings,
    email: &str,
    action: Action,
) -> Result<String, String> {
    let (cfg, saved) = LabConfig::load_or_default()?;
    if !saved {
        return Err("Lab Manager has no saved settings on the server yet.".into());
    }
    let now = Local::now().naive_local();
    let script = |name: &str| cfg.script(name);
    match action {
        Action::RefreshPcs => refresh_pcs(shared, &cfg),
        Action::Pcs { r#do, pcs } => {
            let pcs = checked_pcs(&cfg, &pcs)?;
            let body = pc_body(&cfg, r#do, &pcs);
            start_job(shared, email, r#do.title(), body, After::Nothing)
        }
        Action::PracticalStart {
            title,
            extension,
            upload,
            pcs,
            ends_at,
        } => {
            let upload_name = lock(shared).upload.clone();
            start_practical(
                &cfg,
                email,
                &title,
                &extension,
                &upload,
                &upload_name,
                &pcs,
                &ends_at,
                now,
            )
        }
        Action::End => change_activity(email, |def| {
            if def.is_over(now) {
                return Err("It has already ended.".into());
            }
            def.ended = true;
            Ok("ended (the work is being collected)")
        }),
        Action::CollectAgain => change_activity(email, |def| {
            def.collect_again = def.collect_again.wrapping_add(1);
            Ok("collect again")
        }),
        Action::Close => {
            let def = PracticalDef::load()?.ok_or("Nothing is running.")?;
            if !def.is_over(now) {
                return Err("End it first.".into());
            }
            std::fs::remove_file(practical::def_path())
                .map_err(|e| format!("cannot remove {}: {e}", practical::def_path().display()))?;
            note(&format!("Phone ({email}): \"{}\" closed.", def.title));
            Ok("Closed. The collected work stays on the server.".into())
        }
        Action::ExamModeOn { programs, typed } => {
            if typed.trim() != TYPED_EXAM {
                return Err(format!("Type {TYPED_EXAM} to turn exam mode on."));
            }
            let choices = load_programs(&cfg)
                .as_ref()
                .map(exam::program_choices)
                .unwrap_or_default();
            if let Some(bad) = programs.iter().find(|p| !choices.contains(p)) {
                return Err(format!("{bad} is not on the allowed programs list."));
            }
            let body = exam::on_body(script, &programs)?;
            ensure_free(shared)?;
            let progress = SetupProgress::load_from(&SetupProgress::path())?.unwrap_or_default();
            exam::prepare_on(
                &progress.web_filter_mode,
                &progress.app_locker_mode,
                programs,
                now,
            )?;
            start_job(shared, email, "Exam mode on", body, After::ExamMode(true))
        }
        Action::ExamModeOff => {
            let mode = ExamMode::load()?.ok_or("Exam mode is not on.")?;
            let body = exam::off_body(script, &mode);
            start_job(shared, email, "Exam mode off", body, After::ExamMode(false))
        }
        Action::Filter { mode, typed } => {
            if exam::is_on() {
                return Err("Exam mode is on: turn it off first.".into());
            }
            if mode == "Off" && typed.trim() != TYPED_OFF {
                return Err(format!("Type {TYPED_OFF} to switch the web filter off."));
            }
            let (mode, body) = filter_body(&cfg, &mode)?;
            let title = match mode {
                "AllowList" => "Web filter: allow-list",
                "BlockList" => "Web filter: block-list",
                _ => "Web filter: off",
            };
            start_job(shared, email, title, body, After::Filter(mode))
        }
        Action::UpdatesNow => {
            if exam::is_on() {
                return Err("Exam mode is on: updates wait until it is off.".into());
            }
            let schedule = Schedules::load()?.updates;
            if let Some(problem) = schedule.problem() {
                return Err(format!(
                    "The update settings need fixing at the server: {problem}"
                ));
            }
            let body = format!(
                "& {} {}",
                ps_quote(&cfg.script("Start-LabWindowsUpdate.ps1")),
                schedule.script_args(&cfg.pc_names(), &cfg.server_name)
            );
            start_job(shared, email, "Windows updates", body, After::Nothing)
        }
        Action::Backup { password, again } => {
            if let Some(problem) = crate::backup::password_problem(&password, &again) {
                return Err(problem.to_string());
            }
            ensure_free(shared)?;
            let dir = crate::backup::backups_dir(&cfg);
            crate::custom_scripts::ensure_root(&dir)?;
            let staging = crate::backup_page::work_dir(&cfg, "staging");
            let body = format!(
                "& {} -Destination {}",
                ps_quote(&cfg.script("Backup-LabSettings.ps1")),
                ps_quote(&staging.to_string_lossy())
            );
            start_job(
                shared,
                email,
                "Backup",
                body,
                After::Backup { staging, password },
            )
        }
        Action::PhoneOff => phone_off(settings, email, &cfg, now),
    }
}

#[allow(clippy::too_many_arguments)]
fn start_practical(
    cfg: &LabConfig,
    email: &str,
    title: &str,
    extension: &str,
    upload: &str,
    uploaded: &str,
    pcs: &[String],
    ends_at: &str,
    now: NaiveDateTime,
) -> Result<String, String> {
    if PracticalDef::load()?.is_some() {
        return Err("A practical or exam is still open. End and close it first.".into());
    }
    let (start_file, extension) = if upload.is_empty() {
        (String::new(), extension.trim().to_ascii_lowercase())
    } else {
        if upload != uploaded {
            return Err("Upload the starting file again.".into());
        }
        let ext = Path::new(upload)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        (upload.to_string(), ext)
    };
    let computers = if pcs.is_empty() {
        Vec::new()
    } else {
        checked_pcs(cfg, pcs)?
    };
    let mut def = PracticalDef {
        kind: ActivityKind::Practical,
        title: title.trim().to_string(),
        start_file,
        extension,
        computers,
        ends_at: ends_at.trim().to_string(),
        ..PracticalDef::default()
    };
    if let Some(problem) = def.problem() {
        return Err(problem.to_string());
    }
    def.id = practical::new_id(&def.title, now);
    def.started = Some(now);
    if !def.start_file.is_empty() {
        let dir = practical::share_dir(cfg).join(&def.id);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let source = uploads_dir().join(&def.start_file);
        std::fs::copy(&source, dir.join(&def.start_file))
            .map_err(|e| format!("cannot copy the starting file: {e}"))?;
    }
    def.save()?;
    note(&format!(
        "Phone ({email}): practical \"{}\" started.",
        def.title
    ));
    Ok("Practical started. Students can check in now.".into())
}

fn change_activity(
    email: &str,
    change: impl FnOnce(&mut PracticalDef) -> Result<&'static str, String>,
) -> Result<String, String> {
    let mut def = PracticalDef::load()?.ok_or("Nothing is running.")?;
    let what = change(&mut def)?;
    def.save()?;
    note(&format!("Phone ({email}): \"{}\" {what}.", def.title));
    Ok("Done.".into())
}

fn phone_off(
    settings: &PhoneSettings,
    email: &str,
    cfg: &LabConfig,
    now: NaiveDateTime,
) -> Result<String, String> {
    let mut off = settings.clone();
    off.enabled = false;
    off.turned_off_at = Some(now);
    off.turned_off_by = email.to_string();
    off.save()?;
    note(&format!(
        "Phone ({email}): phone access turned off. Turn it on again in Lab Manager on the server."
    ));
    let body = format!(
        "& {} -Action Stop",
        ps_quote(&cfg.script("Install-LabTunnel.ps1"))
    );
    // Not behind the task lock: stopping the tunnel must work while anything else runs.
    std::thread::spawn(move || {
        if let Err(e) = service::run_script_capture("Phone access: stop the tunnel", &body) {
            note(&format!("Phone access: the tunnel was not stopped: {e}"));
        }
    });
    Ok("Phone access is off. Turn it on again in Lab Manager on the server.".into())
}

fn ensure_free(shared: &Arc<Mutex<Shared>>) -> Result<(), String> {
    match &lock(shared).job {
        Some(job) if job.running => Err(format!("Wait: \"{}\" is still running.", job.title)),
        _ => Ok(()),
    }
}

fn refresh_pcs(shared: &Arc<Mutex<Shared>>, cfg: &LabConfig) -> Result<String, String> {
    {
        let mut s = lock(shared);
        if s.pcs.refreshing {
            return Ok("Already checking.".into());
        }
        s.pcs.refreshing = true;
    }
    let body = format!("& {}", ps_quote(&cfg.script("Get-LabStatus.ps1")));
    let shared = shared.clone();
    std::thread::spawn(move || {
        let result = service::run_script_capture("Phone: PC status", &body).and_then(|out| {
            let line = out
                .lines()
                .find_map(|l| l.trim().strip_prefix("LABSTATUS:"))
                .ok_or("no status in the answer")?;
            serde_json::from_str::<Vec<PcStatus>>(line).map_err(|e| format!("status not read: {e}"))
        });
        let mut s = lock(&shared);
        s.pcs.refreshing = false;
        match result {
            Ok(list) => {
                s.pcs.list = list;
                s.pcs.refreshed = Some(Local::now().naive_local());
                s.pcs.error.clear();
            }
            Err(e) => s.pcs.error = e,
        }
    });
    Ok("Checking the PCs.".into())
}

/// Runs a change in the background, behind the task lock, one at a time.
fn start_job(
    shared: &Arc<Mutex<Shared>>,
    email: &str,
    title: &str,
    body: String,
    after: After,
) -> Result<String, String> {
    {
        let mut s = lock(shared);
        if let Some(job) = &s.job {
            if job.running {
                if let After::Backup { staging, .. } = &after {
                    let _ = std::fs::remove_dir_all(staging);
                }
                return Err(format!("Wait: \"{}\" is still running.", job.title));
            }
        }
        s.job = Some(JobView {
            title: title.to_string(),
            by: email.to_string(),
            started: Local::now().format("%H:%M").to_string(),
            running: true,
            ok: false,
            text: String::new(),
        });
    }
    note(&format!("Phone ({email}): {title} started."));
    let started = format!("{title}: started.");
    let (shared, email, title) = (shared.clone(), email.to_string(), title.to_string());
    std::thread::spawn(move || {
        let result = run_job(&title, &body, after);
        let (ok, text) = match &result {
            Ok(text) => (true, text.clone()),
            Err(e) => (false, e.clone()),
        };
        note(&format!(
            "Phone ({email}): {title} {}.",
            if ok { "finished" } else { "failed" }
        ));
        if let Some(job) = lock(&shared).job.as_mut() {
            job.running = false;
            job.ok = ok;
            job.text = text;
        }
    });
    Ok(started)
}

fn run_job(title: &str, body: &str, after: After) -> Result<String, String> {
    let waited = std::time::Instant::now();
    let task_lock = loop {
        match service::try_lock() {
            Ok(Some(l)) => break l,
            Ok(None) if waited.elapsed() < LOCK_WAIT => std::thread::sleep(Duration::from_secs(1)),
            Ok(None) => {
                if let After::Backup { staging, .. } = &after {
                    let _ = std::fs::remove_dir_all(staging);
                }
                return Err(
                    "Lab Manager at the server is running a task. Try again in a minute.".into(),
                );
            }
            Err(e) => return Err(e),
        }
    };
    let output = service::run_script_capture(title, body);
    drop(task_lock);
    if let Err(e) = output {
        if let After::Backup { staging, .. } = &after {
            let _ = std::fs::remove_dir_all(staging);
        }
        // Only the first line: the log on the server has the rest.
        return Err(e.lines().next().unwrap_or("failed").to_string());
    }
    match after {
        After::Nothing => Ok("Done.".into()),
        After::Filter(mode) => {
            set_filter_mode(mode)?;
            Ok("Done. Lab PCs use it within a few minutes.".into())
        }
        After::ExamMode(on) => {
            exam::finish_switch(on)?;
            Ok(if on {
                "Exam mode is on. The PCs are restarting.".into()
            } else {
                "Exam mode is off.".into()
            })
        }
        After::Backup { staging, password } => {
            let (cfg, _) = LabConfig::load_or_default()?;
            let progress_path = SetupProgress::path();
            let progress = SetupProgress::load_from(&progress_path)?;
            let (file, _) = crate::backup::save_and_clean(
                &cfg,
                &config::app_settings_path(),
                progress.as_ref().map(|p| (progress_path.as_path(), p)),
                &staging,
                &password,
            )?;
            Ok(format!(
                "Backup saved: {}",
                file.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            ))
        }
    }
}

/// Remembers the filter mode the phone set, where the window reads it.
fn set_filter_mode(mode: &str) -> Result<(), String> {
    let path = SetupProgress::path();
    let Some(mut progress) = SetupProgress::load_from(&path)? else {
        return Ok(());
    };
    progress.web_filter_mode = mode.to_string();
    progress.filter_off_for_updates = false;
    config::save_json(&path, &progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> LabConfig {
        LabConfig {
            pc_count: 3,
            ..LabConfig::default()
        }
    }

    #[test]
    fn actions_are_read_from_json() {
        let a: Action =
            serde_json::from_str(r#"{"Action":"Pcs","Do":"Restart","Pcs":["LAB-01"]}"#).unwrap();
        assert_eq!(
            a,
            Action::Pcs {
                r#do: PcDo::Restart,
                pcs: vec!["LAB-01".into()]
            }
        );
        let a: Action =
            serde_json::from_str(r#"{"Action":"Filter","Mode":"Off","Typed":"OFF"}"#).unwrap();
        assert!(matches!(a, Action::Filter { .. }));
        assert!(serde_json::from_str::<Action>(r#"{"Action":"RunCommand","Text":"x"}"#).is_err());
        assert!(serde_json::from_str::<Action>(r#"{"Action":"Pcs","Do":"Format"}"#).is_err());
        let a: Action = serde_json::from_str(r#"{"Action":"PhoneOff"}"#).unwrap();
        assert_eq!(a, Action::PhoneOff);
    }

    #[test]
    fn pc_names_are_checked_against_the_lab() {
        let c = cfg();
        assert_eq!(checked_pcs(&c, &[]).unwrap().len(), 3);
        assert_eq!(checked_pcs(&c, &["lab-02".into()]).unwrap(), vec!["LAB-02"]);
        assert!(checked_pcs(&c, &["LAB-09".into()]).is_err());
        assert!(checked_pcs(&c, &["LAB-01'; Remove-Item C:\\".into()]).is_err());
        let body = pc_body(&c, PcDo::Restart, &["LAB-02".into()]);
        assert!(body.ends_with("-Action Restart -ComputerName 'LAB-02'"));
        let body = pc_body(&c, PcDo::PowerOn, &["LAB-01".into()]);
        assert!(body.contains("Start-LabPCs.ps1' -ComputerName 'LAB-01'"));
    }

    #[test]
    fn filter_modes_are_fixed() {
        let c = cfg();
        let (mode, body) = filter_body(&c, "BlockList").unwrap();
        assert_eq!(mode, "BlockList");
        assert!(body.contains("-Mode BlockList") && body.contains("-Step EdgeOpen"));
        assert!(filter_body(&c, "AllowList")
            .unwrap()
            .1
            .contains("EdgeAllowList"));
        assert!(filter_body(&c, "Exam").is_err());
        assert!(filter_body(&c, "Off; Stop-Computer").is_err());
    }

    #[test]
    fn upload_names_and_queries() {
        assert_eq!(
            clean_upload_name("Sheet 3.ods").as_deref(),
            Some("Sheet 3.ods")
        );
        assert_eq!(clean_upload_name("Task.DOCX").as_deref(), Some("Task.DOCX"));
        assert!(clean_upload_name("..\\x.docx").is_none());
        assert!(clean_upload_name("a/b.docx").is_none());
        assert!(clean_upload_name("run.exe").is_none());
        assert!(clean_upload_name(".docx").is_none());
        assert_eq!(
            decode_query_value("Sheet%203.ods").as_deref(),
            Some("Sheet 3.ods")
        );
        assert_eq!(decode_query_value("a+b").as_deref(), Some("a b"));
        assert!(decode_query_value("%zz").is_none());
        assert_eq!(
            query_value("x=1&name=A%2Eb", "name").as_deref(),
            Some("A.b")
        );
        assert!(query_value("x=1", "name").is_none());
    }
}
