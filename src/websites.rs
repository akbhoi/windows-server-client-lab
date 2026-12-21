//! The Websites page: the web filter's mode, and the allowed and blocked site lists.
//!
//! The lists stay plain text files (`AllowedSites.txt`, `BlockedSites.txt`) with their
//! comments; this page shows them as rows under their section headings, adds a site from
//! anything pasted (a full address is cut down to its domain), and applies a change with
//! the same tasks as before (`tabs::filter_task`: DNS filter + Edge policy in one task).

use crate::runner::{LineKind, TaskKind};
use crate::tabs::{filter_task, lists_problem};
use crate::theme::{self, Tone};
use crate::{config, validate, LabApp};
use eframe::egui::{self, Ui};

/// Which of the two lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Allowed,
    Blocked,
}

impl List {
    fn title(self) -> &'static str {
        match self {
            List::Allowed => "Allowed sites",
            List::Blocked => "Blocked sites",
        }
    }

    /// The filter mode in which this list is used.
    fn mode(self) -> &'static str {
        match self {
            List::Allowed => "AllowList",
            List::Blocked => "BlockList",
        }
    }
}

/// Editing state of the page that is not part of the lists themselves.
#[derive(Default)]
pub struct WebsitesPage {
    /// The lists as last read from or written to the share.
    pub saved: (String, String),
    input: (String, String),
    search: (String, String),
    /// Show the list as editable text (for pasting many lines) instead of rows.
    as_text: (bool, bool),
    /// The tab chosen by hand (0 allowed, 1 blocked); None shows the list in use.
    tab: Option<usize>,
    /// The filter mode was asked from the server in this session.
    pub checked: bool,
}

/// The section heading that new sites are added under.
const ADDED_HEADING: &str = "# --- Added in Lab Manager ---";

/// Start of a site that is switched off: a comment for the scripts (they ignore everything
/// after #), an unticked row on this page.
const OFF_PREFIX: &str = "# off:";

/// One line of a list file, as the page shows it.
#[derive(Debug, PartialEq, Eq)]
pub enum Row {
    /// A section heading such as "# --- Khan Academy ---".
    Heading(String),
    /// A site; `name` is the cleaned domain, or the line as typed when it is not valid.
    /// `on` is false for a site switched off (`# off: example.org`).
    Site {
        line: usize,
        name: String,
        note: String,
        valid: bool,
        on: bool,
    },
}

/// The headings and sites of a list, in file order. Other comments and blank lines are
/// left out (they stay in the file).
pub fn rows(text: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for (line, raw) in text.lines().enumerate() {
        let mut trimmed = raw.trim();
        let off = trimmed.starts_with(OFF_PREFIX);
        if off {
            trimmed = trimmed[OFF_PREFIX.len()..].trim();
        }
        if let Some(comment) = trimmed.strip_prefix('#').filter(|_| !off) {
            if comment.contains("---") {
                let heading = comment.trim().trim_matches('-').trim();
                if !heading.is_empty() {
                    rows.push(Row::Heading(heading.to_string()));
                }
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        let (content, note) = match trimmed.split_once('#') {
            Some((content, note)) => (content.trim(), note.trim().to_string()),
            None => (trimmed, String::new()),
        };
        let (names, _) = validate::parse_site_list(content);
        let (name, valid) = match names.first() {
            Some(name) => (name.clone(), true),
            None => (content.to_string(), false),
        };
        rows.push(Row::Site {
            line,
            name,
            note,
            valid,
            on: !off,
        });
    }
    rows
}

/// The domains in a list that are switched on (what the filter uses).
fn domains(text: &str) -> Vec<String> {
    validate::parse_site_list(text).0
}

/// The domains in a list that are switched off.
fn off_domains(text: &str) -> Vec<String> {
    rows(text)
        .into_iter()
        .filter_map(|row| match row {
            Row::Site {
                name,
                on: false,
                valid: true,
                ..
            } => Some(name),
            _ => None,
        })
        .collect()
}

/// Switches the site on one line (by its number in the file) on or off. The line keeps its
/// note; a site switched off becomes a comment the scripts skip.
pub fn set_line_on(text: &mut String, line: usize, on: bool) {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len() + OFF_PREFIX.len());
    for (i, l) in text.lines().enumerate() {
        let trimmed = l.trim();
        if i != line {
            out.push_str(l);
        } else if on {
            out.push_str(trimmed.strip_prefix(OFF_PREFIX).unwrap_or(trimmed).trim());
        } else if trimmed.starts_with(OFF_PREFIX) {
            out.push_str(trimmed);
        } else {
            let _ = write!(out, "{OFF_PREFIX} {trimmed}");
        }
        out.push('\n');
    }
    *text = out;
}

/// What a typed or pasted address becomes in the list, or why it cannot be added.
pub fn check_new_site(text: &str, input: &str) -> Result<String, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err(String::new());
    }
    if input.contains('\n') || input.split_whitespace().count() > 1 {
        return Err("One site at a time. Use \"Edit as text\" to paste many.".into());
    }
    let (names, _) = validate::parse_site_list(input);
    let Some(name) = names.into_iter().next() else {
        return Err(format!("\"{input}\" is not a website address."));
    };
    for listed in domains(text) {
        if listed == name {
            return Err(format!("{name} is already in this list."));
        }
        if name.ends_with(&format!(".{listed}")) {
            return Err(format!("{name} is already covered by {listed}."));
        }
    }
    if off_domains(text).contains(&name) {
        return Err(format!(
            "{name} is in this list but switched off: tick it below."
        ));
    }
    Ok(name)
}

/// Adds a site at the end of the list, under the "Added in Lab Manager" heading.
pub fn add_site(text: &mut String, name: &str) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    if !text.lines().any(|l| l.trim() == ADDED_HEADING) {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(ADDED_HEADING);
        text.push('\n');
    }
    text.push_str(name);
    text.push('\n');
}

/// Removes one line (by its number in the file) from a list.
pub fn remove_line(text: &mut String, line: usize) {
    let mut out = String::with_capacity(text.len());
    for (i, l) in text.lines().enumerate() {
        if i != line {
            out.push_str(l);
            out.push('\n');
        }
    }
    *text = out;
}

/// Sites added, removed or switched on or off between two versions of a list.
pub fn change_count(saved: &str, now: &str) -> usize {
    let (old, new) = (domains(saved), domains(now));
    old.iter().filter(|d| !new.contains(d)).count()
        + new.iter().filter(|d| !old.contains(d)).count()
}

/// Sites that must never be removed from the allowed list: the lab network itself.
fn locked(app: &LabApp, list: List, name: &str) -> bool {
    is_locked_site(list, name, &app.cfg.domain)
}

/// True for the lab network's own names, which the allowed list must keep (`domain` is the
/// lab's domain, `lab.internal`).
pub fn is_locked_site(list: List, name: &str, domain: &str) -> bool {
    list == List::Allowed
        && (name.eq_ignore_ascii_case(domain) || name.eq_ignore_ascii_case("in-addr.arpa"))
}

/// The line of a site in a list (switched on or off), by its cleaned name.
pub fn site_line(text: &str, name: &str) -> Option<(usize, bool)> {
    rows(text).into_iter().find_map(|row| match row {
        Row::Site {
            line,
            name: n,
            on,
            valid: true,
            ..
        } if n.eq_ignore_ascii_case(name) => Some((line, on)),
        _ => None,
    })
}

/// Why the two lists cannot be saved, or how many sites each has switched on.
pub fn check_lists(allowed: &str, blocked: &str, domain: &str) -> Result<(usize, usize), String> {
    let (good_allowed, bad_allowed) = validate::parse_site_list(allowed);
    let (good_blocked, bad_blocked) = validate::parse_site_list(blocked);
    if !bad_allowed.is_empty() || !bad_blocked.is_empty() {
        let bad: Vec<String> = bad_allowed.into_iter().chain(bad_blocked).collect();
        return Err(format!(
            "Not saved: these lines are not website addresses: {}",
            bad.join(", ")
        ));
    }
    let domain = domain.to_ascii_lowercase();
    if !good_allowed.contains(&domain) {
        return Err(format!(
            "Not saved: the allowed list must keep \"{domain}\" (the lab network itself), or \
             the PCs stop working."
        ));
    }
    if good_blocked.contains(&domain) {
        return Err(format!(
            "Not saved: \"{domain}\" (the lab network) must not be blocked."
        ));
    }
    Ok((good_allowed.len(), good_blocked.len()))
}

fn text_of(app: &mut LabApp, list: List) -> &mut String {
    match list {
        List::Allowed => &mut app.allowed_sites,
        List::Blocked => &mut app.blocked_sites,
    }
}

pub const FILTER_PREFIX: &str = "LABFILTER:";

#[derive(Debug, serde::Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
struct FilterState {
    mode: String,
    #[serde(default)]
    count: u32,
}

/// The mode in the `LABFILTER:` line of `Set-LabWebFilter.ps1 -Mode Show`: "AllowList",
/// "BlockList" or "Off"; None when the line is missing or the script could not tell.
pub fn parse_filter_mode(output: &[String]) -> Result<Option<String>, String> {
    let line = output
        .iter()
        .rev()
        .find(|l| l.starts_with(FILTER_PREFIX))
        .ok_or("the result line is missing")?;
    let state: FilterState =
        serde_json::from_str(&line[FILTER_PREFIX.len()..]).map_err(|e| e.to_string())?;
    Ok(matches!(state.mode.as_str(), "AllowList" | "BlockList" | "Off").then_some(state.mode))
}

/// Reads the filter mode from the server once, the first time the page is opened.
fn check_once(app: &mut LabApp) {
    if app.websites.checked || app.saved_cfg.is_none() || app.runner.query_busy() {
        return;
    }
    let task = status_task(app);
    if app.start_quiet(task) {
        app.websites.checked = true;
    }
}

/// The filter mode the page goes by: the server's own answer when it was read (see
/// `LabApp::filter_live`), otherwise the mode Lab Manager last set.
pub fn current_mode(app: &LabApp) -> String {
    app.filter_live
        .clone()
        .unwrap_or_else(|| app.progress.web_filter_mode.clone())
}

/// While exam mode is on, applying a filter mode here would open the exam's lock.
fn exam_warning(ui: &mut Ui) {
    if crate::exam::is_on() {
        theme::callout(
            ui,
            theme::Tone::Warning,
            "Exam mode is on. Changing the filter here would undo the exam's website lock. \
             Turn exam mode off on the Practical & exam page first.",
        );
        ui.add_space(theme::space::M);
    }
}

pub fn page(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Websites",
        "The web filter works in the server's DNS, so it covers every program on the lab PCs.",
    );
    exam_warning(ui);
    lists_problem(app, ui);
    // Before step 5 there is no Config folder: saving here would create a stray folder tree.
    if !app.cfg.config_dir().is_dir() {
        return;
    }
    check_once(app);
    mode_strip(app, ui);
    ui.add_space(theme::space::M);
    apply_bar(app, ui);
    let mode = current_mode(app);
    let mut tab = app
        .websites
        .tab
        .unwrap_or(usize::from(mode == List::Blocked.mode()));
    let labels = [List::Allowed, List::Blocked].map(|list| {
        let used = if mode == list.mode() { ", in use" } else { "" };
        format!(
            "{} ({}{used})",
            list.title(),
            domains(text_of(app, list)).len()
        )
    });
    if theme::tabs(ui, &labels, &mut tab) {
        app.websites.tab = Some(tab);
    }
    let list = if tab == 1 {
        List::Blocked
    } else {
        List::Allowed
    };
    let subtitle = match (mode == list.mode(), list) {
        (true, _) => "In use now. Untick a site to switch it off without deleting it.",
        (false, List::Allowed) => {
            "Used when the allow-list is on. Untick a site to switch it off without deleting it."
        }
        (false, List::Blocked) => {
            "Used when the block-list is on. Untick a site to switch it off without deleting it."
        }
    };
    theme::card(ui, None, list.title(), subtitle, |ui| {
        list_editor(app, ui, list)
    });
}

/// The filter's mode and the buttons that change it.
fn mode_strip(app: &mut LabApp, ui: &mut Ui) {
    const MODES: [(&str, &str); 3] = [
        ("Allow-list", "AllowList"),
        ("Block-list", "BlockList"),
        ("Off", "Off"),
    ];
    let mode = current_mode(app);
    let source = if app.filter_live.is_some() {
        "as read from the server"
    } else {
        "as last set by Lab Manager"
    };
    let (tone, text) = match mode.as_str() {
        "AllowList" => (
            Tone::Success,
            format!(
                "Web filter: allow-list is on. Lab PCs reach only the {} allowed sites ({source}).",
                domains(&app.allowed_sites).len()
            ),
        ),
        "BlockList" => (
            Tone::Warning,
            format!(
                "Web filter: block-list is on. Lab PCs reach every site except the {} blocked ones \
                 ({source}).",
                domains(&app.blocked_sites).len()
            ),
        ),
        "Off" => (
            Tone::Error,
            format!("Web filter is off: lab PCs reach every website ({source})."),
        ),
        _ => (
            Tone::Info,
            "Lab Manager has not set the web filter on this server yet. Press Check to read it."
                .to_string(),
        ),
    };
    theme::callout(ui, tone, &text);
    ui.add_space(theme::space::S);
    let busy = app.runner.is_busy();
    ui.horizontal_wrapped(|ui| {
        ui.label("Mode:");
        let labels: Vec<&str> = MODES.iter().map(|(label, _)| *label).collect();
        let chosen = MODES.iter().position(|(_, m)| *m == mode);
        if let Some(i) = theme::segmented(ui, !busy, &labels, chosen) {
            switch_mode(app, MODES[i].1);
        }
        ui.add_space(theme::space::M);
        let check_label = format!("{} Check", theme::icon::REFRESH);
        if theme::button(ui, !app.runner.query_busy(), &check_label) {
            let task = status_task(app);
            app.start(task);
        }
    });
}

/// Reads the filter's mode from the server. Only reads.
pub fn status_task(app: &LabApp) -> crate::PendingTask {
    let mut task = app.script_task("Web filter: status", "Set-LabWebFilter.ps1", "-Mode Show");
    task.kind = TaskKind::Filter;
    task
}

/// Saves the lists and switches the filter to another mode (block-list and off ask first).
fn switch_mode(app: &mut LabApp, mode: &'static str) {
    if !save_sites(app) {
        return;
    }
    match mode {
        "AllowList" => {
            let task = filter_task(app, "Web filter: allow-list", "AllowList", "EdgeAllowList");
            app.start(task);
        }
        "BlockList" => {
            let task = filter_task(app, "Web filter: block-list", "BlockList", "EdgeOpen");
            app.ask(
                "Switch to block-list mode?",
                "Switch to block-list",
                "The lab PCs can then reach every website except the blocked ones. Adult and \
                 malware sites stay blocked by the family-safe DNS.",
                None,
                task,
            );
        }
        _ => {
            let task = filter_task(app, "Web filter: off", "Off", "EdgeOpen");
            app.ask(
                "Turn the web filter off?",
                "Turn the filter off",
                "The lab PCs, and Edge, can then reach every website. Use only when needed and \
                 turn it back on afterwards.",
                None,
                task,
            );
        }
    }
}

/// Add box, search, and the rows (or the text) of one list.
fn list_editor(app: &mut LabApp, ui: &mut Ui, list: List) {
    // Each list keeps its own add box, search and text toggle. They are taken out of the
    // page state while the list itself is edited, and put back at the end.
    let blocked = list == List::Blocked;
    let (input, search, as_text) = editor_fields(&mut app.websites, blocked);
    let mut input = std::mem::take(input);
    let mut search = std::mem::take(search);
    let mut as_text = *as_text;

    let check = check_new_site(text_of(app, list), &input);
    let hint_text = match &check {
        Ok(name) => {
            format!("Adds {name}, which also covers its sub-sites (www.{name} and others).")
        }
        Err(_) => String::new(),
    };
    let ok = match &check {
        Ok(_) => Ok(hint_text.as_str()),
        Err(problem) => Err(problem.as_str()),
    };
    let hint = "Add a website: paste an address, e.g. https://www.example.org/page";
    if theme::add_box(ui, &mut input, hint, ok) {
        if let Ok(name) = &check {
            add_site(text_of(app, list), name);
            input.clear();
        }
    }
    ui.add_space(theme::space::S);
    ui.horizontal(|ui| {
        if !as_text {
            theme::search_box(ui, &mut search);
        }
        ui.checkbox(&mut as_text, "Edit as text");
    });
    ui.add_space(theme::space::XS);
    if as_text {
        theme::hint(
            ui,
            "One domain per line; text after # is a comment, and \"# off: example.org\" is a site \
             switched off. Full addresses are cut down to the domain when you apply.",
        );
        ui.add(
            egui::TextEdit::multiline(text_of(app, list))
                .code_editor()
                .desired_rows(16)
                .desired_width(f32::INFINITY),
        );
    } else {
        site_rows(app, ui, list, &search);
    }

    let fields = editor_fields(&mut app.websites, blocked);
    *fields.0 = input;
    *fields.1 = search;
    *fields.2 = as_text;
}

/// The add box, search box and text toggle of one list.
fn editor_fields(page: &mut WebsitesPage, blocked: bool) -> (&mut String, &mut String, &mut bool) {
    if blocked {
        (&mut page.input.1, &mut page.search.1, &mut page.as_text.1)
    } else {
        (&mut page.input.0, &mut page.search.0, &mut page.as_text.0)
    }
}

/// The rows of one list, grouped under their headings: a tick to switch a site on or off and
/// a bin to delete it.
fn site_rows(app: &mut LabApp, ui: &mut Ui, list: List, search: &str) {
    let rows = rows(text_of(app, list));
    let search = search.trim().to_ascii_lowercase();
    let mut remove: Option<usize> = None;
    let mut switch: Option<(usize, bool)> = None;
    let mut heading: Option<&str> = None;
    let mut shown = 0;
    for row in &rows {
        match row {
            Row::Heading(text) => heading = Some(text),
            Row::Site {
                line,
                name,
                note,
                valid,
                on,
            } => {
                if !search.is_empty()
                    && !name.contains(&search)
                    && !note.to_ascii_lowercase().contains(&search)
                {
                    continue;
                }
                if let Some(text) = heading.take() {
                    theme::list_heading(ui, text);
                }
                shown += 1;
                let tip = format!("Delete {name} from this list");
                let mut value = *on;
                let response = theme::TickRow {
                    name,
                    note,
                    mono: true,
                    problem: (!valid).then_some("not a website address"),
                    locked: locked(app, list, name).then_some("needed by the lab"),
                    remove: Some(&tip),
                    ..Default::default()
                }
                .show(ui, &mut value);
                if response.toggled {
                    switch = Some((*line, value));
                }
                if response.removed {
                    remove = Some(*line);
                }
            }
        }
    }
    if let Some((line, on)) = switch {
        set_line_on(text_of(app, list), line, on);
    }
    if shown == 0 {
        theme::empty_state(
            ui,
            theme::icon::WEBSITES,
            if search.is_empty() {
                "This list is empty. Add a website above."
            } else {
                "No site in this list matches the search."
            },
        );
    }
    if let Some(line) = remove {
        remove_line(text_of(app, list), line);
    }
}

/// The page's save bar: "Apply to the lab", enabled while the lists on screen differ from the
/// saved ones, and "Undo the changes".
fn apply_bar(app: &mut LabApp, ui: &mut Ui) {
    let allowed_changed = app.allowed_sites != app.websites.saved.0;
    let blocked_changed = app.blocked_sites != app.websites.saved.1;
    let changed = allowed_changed || blocked_changed;
    let changes = match change_count(&app.websites.saved.0, &app.allowed_sites)
        + change_count(&app.websites.saved.1, &app.blocked_sites)
    {
        // Only comments or the order changed: still something to save.
        0 if changed => 1,
        n => n,
    };
    let busy = app.runner.is_busy();
    match theme::save_bar(ui, "Apply to the lab", changed && !busy, changes) {
        Some(theme::BarAction::Save) => apply(app, allowed_changed, blocked_changed),
        Some(theme::BarAction::Undo) => {
            app.allowed_sites.clone_from(&app.websites.saved.0);
            app.blocked_sites.clone_from(&app.websites.saved.1);
        }
        None => {}
    }
}

/// Saves the lists, then updates the filter only when the list in use changed.
fn apply(app: &mut LabApp, allowed_changed: bool, blocked_changed: bool) {
    if !save_sites(app) {
        return;
    }
    match current_mode(app).as_str() {
        "AllowList" if allowed_changed => {
            let task = filter_task(app, "Web filter: allow-list", "AllowList", "EdgeAllowList");
            app.start(task);
        }
        "BlockList" if blocked_changed => {
            let task = filter_task(app, "Web filter: block-list", "BlockList", "EdgeOpen");
            app.start(task);
        }
        "AllowList" | "BlockList" | "Off" => app.note(
            LineKind::Success,
            "Saved. The list you changed is not in use now, so the PCs need no update.",
        ),
        _ => {
            // The app does not know the mode (set before Lab Manager tracked it, or by hand).
            let task = filter_task(app, "Web filter: allow-list", "AllowList", "EdgeAllowList");
            app.ask(
                "Turn on the allow-list with these sites?",
                "Turn on the allow-list",
                "Lab Manager does not know which mode the web filter is in. Applying turns on the \
                 allow-list: the lab PCs then reach only the allowed sites. Press Check first to \
                 read the mode from the server.",
                None,
                task,
            );
        }
    }
}

/// Checks and saves both lists. Returns false (and says why) when they cannot be saved.
pub fn save_sites(app: &mut LabApp) -> bool {
    let (allowed, blocked) =
        match check_lists(&app.allowed_sites, &app.blocked_sites, &app.cfg.domain) {
            Ok(counts) => counts,
            Err(e) => {
                app.note(LineKind::Error, e);
                return false;
            }
        };
    let dir = app.cfg.config_dir();
    let allowed_text = clean_list_text(&app.allowed_sites);
    let blocked_text = clean_list_text(&app.blocked_sites);
    let result = config::write_text(&dir.join("AllowedSites.txt"), &allowed_text)
        .and_then(|_| config::write_text(&dir.join("BlockedSites.txt"), &blocked_text));
    match result {
        Ok(()) => {
            app.runner.note(
                LineKind::Info,
                format!("Lists saved ({allowed} allowed, {blocked} blocked)."),
            );
            app.websites.saved = (allowed_text.clone(), blocked_text.clone());
            app.sites_stamp = Some(app.sites_stamp_now());
            app.allowed_sites = allowed_text;
            app.blocked_sites = blocked_text;
            true
        }
        Err(e) => {
            app.note(LineKind::Error, e);
            false
        }
    }
}

/// Keeps comments and blank lines, turns pasted addresses into plain domain names.
pub fn clean_list_text(text: &str) -> String {
    let mut out = String::new();
    for raw in text.lines() {
        let (content, comment) = match raw.find('#') {
            Some(i) => (&raw[..i], &raw[i..]),
            None => (raw, ""),
        };
        let (names, _) = validate::parse_site_list(content);
        let line = match (names.first(), comment.is_empty()) {
            (Some(name), true) => name.clone(),
            (Some(name), false) => format!("{name}  {comment}"),
            (None, _) => comment.to_string(),
        };
        out.push_str(&line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "# Intro comment\n\n# --- Lab network ---\nlab.internal\n\n# --- Khan ---\nkhanacademy.org  # videos\nbad name here\n";

    #[test]
    fn two_sites_on_one_line_are_refused_not_dropped() {
        // save_sites refuses the list when parse_site_list reports a bad line, so
        // clean_list_text never gets the chance to keep only the first name.
        let (good, bad) = validate::parse_site_list("example.com google.com\nkhanacademy.org\n");
        assert_eq!(good, vec!["khanacademy.org".to_string()]);
        assert_eq!(bad, vec!["example.com google.com".to_string()]);
    }

    #[test]
    fn list_text_cleanup_keeps_comments() {
        let cleaned =
            clean_list_text("# Khan\nhttps://www.KhanAcademy.org/math # main\n\nkastatic.org\n");
        assert_eq!(
            cleaned,
            "# Khan\nwww.khanacademy.org  # main\n\nkastatic.org\n"
        );
    }

    #[test]
    fn reads_the_filter_mode_line() {
        let out = |line: &str| vec!["Web filter is ON".to_string(), line.to_string()];
        assert_eq!(
            parse_filter_mode(&out(r#"LABFILTER:{"Mode":"AllowList","Count":42}"#)),
            Ok(Some("AllowList".into()))
        );
        assert_eq!(
            parse_filter_mode(&out(r#"LABFILTER:{"Mode":"Off","Count":0}"#)),
            Ok(Some("Off".into()))
        );
        assert_eq!(
            parse_filter_mode(&out(r#"LABFILTER:{"Mode":"Unknown","Count":0}"#)),
            Ok(None)
        );
        assert!(parse_filter_mode(&out("no line")).is_err());
    }

    #[test]
    fn rows_follow_headings_and_keep_line_numbers() {
        let rows = rows(LIST);
        assert_eq!(rows[0], Row::Heading("Lab network".into()));
        assert_eq!(
            rows[1],
            Row::Site {
                line: 3,
                name: "lab.internal".into(),
                note: String::new(),
                valid: true,
                on: true
            }
        );
        assert_eq!(rows[2], Row::Heading("Khan".into()));
        assert_eq!(
            rows[3],
            Row::Site {
                line: 6,
                name: "khanacademy.org".into(),
                note: "videos".into(),
                valid: true,
                on: true
            }
        );
        assert!(matches!(
            &rows[4],
            Row::Site {
                valid: false,
                line: 7,
                ..
            }
        ));
        assert_eq!(rows.len(), 5);
    }

    #[test]
    fn a_pasted_address_becomes_its_domain() {
        assert_eq!(
            check_new_site(LIST, " https://www.Wikipedia.org/wiki/Rust "),
            Ok("www.wikipedia.org".into())
        );
        assert_eq!(
            check_new_site(LIST, "scratch.mit.edu"),
            Ok("scratch.mit.edu".into())
        );
    }

    #[test]
    fn duplicates_and_covered_sites_are_refused() {
        assert!(check_new_site(LIST, "khanacademy.org")
            .unwrap_err()
            .contains("already in this list"));
        assert!(check_new_site(LIST, "https://www.khanacademy.org/math")
            .unwrap_err()
            .contains("covered by khanacademy.org"));
        // A longer name that only ends in the same letters is not covered.
        assert!(check_new_site(LIST, "notkhanacademy.org").is_ok());
    }

    #[test]
    fn bad_input_is_explained() {
        assert_eq!(check_new_site(LIST, "  "), Err(String::new()));
        assert!(check_new_site(LIST, "not a site").is_err());
        assert!(check_new_site(LIST, "hello")
            .unwrap_err()
            .contains("not a website"));
    }

    #[test]
    fn added_sites_go_under_one_heading() {
        let mut text = LIST.to_string();
        add_site(&mut text, "scratch.mit.edu");
        add_site(&mut text, "code.org");
        assert_eq!(text.matches(ADDED_HEADING).count(), 1);
        assert!(text.ends_with(&format!("{ADDED_HEADING}\nscratch.mit.edu\ncode.org\n")));
        let mut empty = String::new();
        add_site(&mut empty, "code.org");
        assert_eq!(empty, format!("{ADDED_HEADING}\ncode.org\n"));
    }

    #[test]
    fn removing_a_line_keeps_the_rest() {
        let mut text = LIST.to_string();
        remove_line(&mut text, 6);
        assert!(!text.contains("khanacademy"));
        assert!(text.contains("lab.internal\n"));
        assert!(text.contains("# --- Khan ---\nbad name here\n"));
    }

    #[test]
    fn a_site_switched_off_stays_in_the_list() {
        let mut text = LIST.to_string();
        set_line_on(&mut text, 6, false);
        assert!(text.contains("# off: khanacademy.org  # videos\n"));
        // The scripts strip everything after #, so the filter no longer sees it.
        assert!(!domains(&text).contains(&"khanacademy.org".to_string()));
        assert_eq!(change_count(LIST, &text), 1);
        assert!(matches!(
            rows(&text)[3],
            Row::Site { line: 6, on: false, valid: true, ref name, ref note } if name == "khanacademy.org" && note == "videos"
        ));
        assert!(check_new_site(&text, "khanacademy.org")
            .unwrap_err()
            .contains("switched off"));
        // Switched off twice changes nothing; on again restores the line.
        set_line_on(&mut text, 6, false);
        assert_eq!(text.matches(OFF_PREFIX).count(), 1);
        set_line_on(&mut text, 6, true);
        assert_eq!(text, LIST);
        // clean_list_text keeps a switched-off site as it is.
        let mut off = LIST.to_string();
        set_line_on(&mut off, 3, false);
        assert!(clean_list_text(&off).contains("\n# off: lab.internal\n"));
    }

    #[test]
    fn counts_added_and_removed_sites() {
        let mut text = LIST.to_string();
        assert_eq!(change_count(LIST, &text), 0);
        add_site(&mut text, "code.org");
        remove_line(&mut text, 6);
        assert_eq!(change_count(LIST, &text), 2);
    }
}
