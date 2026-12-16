//! Phone access: the teacher's phone reaches a small website served by the Lab Manager service
//! through Cloudflare Tunnel, behind Cloudflare Access (see `phone_web`).
//!
//! `phone-access.json` in `%ProgramData%\LabManager` holds what the window sets on the Phone
//! access page: whether it is on, the Cloudflare team name, the hostname, the Access
//! application's AUD tag and the email addresses that may use it. No secret is in it: the
//! tunnel token goes straight to `Install-LabTunnel.ps1` as an environment variable, which
//! keeps it in a file only administrators and SYSTEM can read.
//!
//! Turning it on happens only at the server (the window); the phone can only turn it off.

use crate::config::{self, app_data_dir};
use crate::validate;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The service answers the tunnel here; nothing outside the server can reach this address.
pub const PORT: u16 = 8470;
/// Most email addresses that may use the phone site.
pub const MAX_EMAILS: usize = 10;
/// Cloudflare's AUD tags are 64 hex characters.
const AUD_LEN: usize = 64;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct PhoneSettings {
    /// True while the phone site answers. Set by the window after the tunnel was installed.
    pub enabled: bool,
    /// The Cloudflare Zero Trust team name: `<team>.cloudflareaccess.com`.
    pub team_name: String,
    /// The public address of the phone site, e.g. `lab.example.org`.
    pub hostname: String,
    /// The Access application's audience (AUD) tag.
    pub aud: String,
    /// Who may use the phone site (lower case). Cloudflare Access checks this too.
    pub emails: Vec<String>,
    /// When and by whom phone access was last turned off from the phone (shown in the window).
    pub turned_off_at: Option<NaiveDateTime>,
    pub turned_off_by: String,
}

impl PhoneSettings {
    pub fn path() -> PathBuf {
        app_data_dir().join("phone-access.json")
    }

    /// The saved settings, or the defaults (off) when there is no file yet.
    pub fn load() -> Result<Self, String> {
        let path = Self::path();
        if path.exists() {
            config::load_json(&path)
        } else {
            Ok(Self::default())
        }
    }

    pub fn save(&self) -> Result<(), String> {
        config::save_json(&Self::path(), self)
    }

    /// `https://<team>.cloudflareaccess.com`: the `iss` of every Access token.
    pub fn issuer(&self) -> String {
        format!("https://{}.cloudflareaccess.com", self.team_name)
    }

    /// Where Cloudflare publishes the keys that sign the team's Access tokens.
    pub fn certs_url(&self) -> String {
        format!("{}/cdn-cgi/access/certs", self.issuer())
    }

    /// Everything that must be fixed before phone access can be turned on.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if !is_team_name(&self.team_name) {
            problems.push(
                "Cloudflare team name: only small letters, digits and hyphens, as in \
                 <team>.cloudflareaccess.com."
                    .to_string(),
            );
        }
        if !validate::is_valid_domain(&self.hostname) {
            problems.push("Hostname: a web address such as lab.example.org.".to_string());
        }
        if !is_aud(&self.aud) {
            problems.push(
                "Application audience (AUD) tag: the 64 letters and digits shown in the \
                 Access application's overview."
                    .to_string(),
            );
        }
        if self.emails.is_empty() {
            problems.push("Add at least one email address.".to_string());
        } else if self.emails.len() > MAX_EMAILS {
            problems.push(format!("At most {MAX_EMAILS} email addresses."));
        }
        for email in &self.emails {
            if !is_email(email) {
                problems.push(format!("\"{email}\" is not an email address."));
            }
        }
        problems
    }

    /// True when `email` (from a checked Access token) is on the list.
    pub fn allows(&self, email: &str) -> bool {
        self.emails.iter().any(|e| e.eq_ignore_ascii_case(email))
    }
}

/// `lab-school`: a Cloudflare team name (a DNS label).
pub fn is_team_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 63
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !text.starts_with('-')
        && !text.ends_with('-')
}

pub fn is_aud(text: &str) -> bool {
    text.len() == AUD_LEN && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// A plain address: one `@`, a sensible local part and a domain.
pub fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c))
        && validate::is_valid_domain(domain)
}

/// The email addresses typed one per line or separated by commas, tidied to lower case.
pub fn parse_emails(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.split([',', ';', '\n', ' ']) {
        let email = part.trim().to_lowercase();
        if !email.is_empty() && !out.contains(&email) {
            out.push(email);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> PhoneSettings {
        PhoneSettings {
            enabled: false,
            team_name: "lab-school".into(),
            hostname: "lab.example.org".into(),
            aud: "a".repeat(64),
            emails: vec!["teacher@example.org".into()],
            ..PhoneSettings::default()
        }
    }

    #[test]
    fn settings_are_checked() {
        assert!(good().problems().is_empty());
        assert_eq!(
            good().certs_url(),
            "https://lab-school.cloudflareaccess.com/cdn-cgi/access/certs"
        );
        let mut s = good();
        s.team_name = "Lab School".into();
        s.hostname = "lab".into();
        s.aud = "xyz".into();
        s.emails = vec!["not-an-email".into()];
        assert_eq!(s.problems().len(), 4);
        s.emails.clear();
        assert!(s.problems().iter().any(|p| p.contains("at least one")));
    }

    #[test]
    fn emails_are_parsed_and_matched() {
        assert_eq!(
            parse_emails("Teacher@Example.org, head@example.org\nteacher@example.org"),
            vec!["teacher@example.org", "head@example.org"]
        );
        assert!(is_email("a.b+c@school.example.in"));
        assert!(!is_email("a@b"));
        assert!(!is_email("a b@example.org"));
        assert!(!is_email("@example.org"));
        let s = good();
        assert!(s.allows("TEACHER@example.org"));
        assert!(!s.allows("someone@example.org"));
    }

    #[test]
    fn json_keys_are_pascal_case() {
        let json = serde_json::to_string(&good()).unwrap();
        for key in [
            "\"Enabled\"",
            "\"TeamName\"",
            "\"Hostname\"",
            "\"Aud\"",
            "\"Emails\"",
        ] {
            assert!(json.contains(key), "{key} missing in {json}");
        }
    }
}
