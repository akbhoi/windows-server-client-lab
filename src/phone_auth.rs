//! The check behind every phone request: Cloudflare Access puts a signed pass (an RS256 JWT)
//! in the `Cf-Access-Jwt-Assertion` header of each request it lets through. The service
//! accepts a request only when that pass is signed by one of the team's current keys, is
//! meant for this Access application (AUD), comes from the team's issuer, has not expired, and
//! names an email address on the Phone access list. Anything else is refused.
//!
//! The keys come from `https://<team>.cloudflareaccess.com/cdn-cgi/access/certs`, as
//! Cloudflare recommends (never a key saved by hand): fetched at the first request, again
//! every few hours, and when a pass names a key that is not known yet (Cloudflare rotates
//! them every six weeks), but at most every few minutes.

use crate::phone::PhoneSettings;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use std::time::{Duration, Instant};

/// The header Cloudflare Access adds to every request it lets through.
pub const HEADER: &str = "Cf-Access-Jwt-Assertion";
/// The keys are fetched again after this long.
const KEYS_MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);
/// A pass with an unknown key fetches the keys again, but not more often than this.
const UNKNOWN_KEY_RETRY: Duration = Duration::from_secs(5 * 60);
/// Clock difference allowed between Cloudflare and the server.
const LEEWAY_SECONDS: u64 = 30;
/// The prefix of the key-fetching script's result line.
const KEYS_PREFIX: &str = "LABKEYS:";

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// No pass at all: the request did not come through Cloudflare Access.
    Missing,
    /// The pass names a key the server does not know (yet).
    UnknownKey,
    /// Bad signature, wrong application or issuer, expired, malformed.
    Invalid(String),
    /// A valid pass for someone who is not on the list.
    NotListed(String),
}

impl Refused {
    /// What the phone is told; the details go to the activity log only.
    pub fn public_text(&self) -> &'static str {
        match self {
            Refused::Missing => "Open this page through its Cloudflare address.",
            Refused::NotListed(_) => "Your email address is not on the lab's phone access list.",
            Refused::UnknownKey | Refused::Invalid(_) => {
                "Your sign-in could not be checked. Reload the page to sign in again."
            }
        }
    }
}

#[derive(Deserialize)]
struct Claims {
    #[serde(default)]
    email: String,
}

/// Checks one pass against the team's keys. Returns the email address it was issued to.
pub fn check(settings: &PhoneSettings, keys: &JwkSet, token: &str) -> Result<String, Refused> {
    let token = token.trim();
    if token.is_empty() {
        return Err(Refused::Missing);
    }
    let header = decode_header(token).map_err(|e| Refused::Invalid(format!("header: {e}")))?;
    if header.alg != Algorithm::RS256 {
        return Err(Refused::Invalid(format!("algorithm {:?}", header.alg)));
    }
    let kid = header
        .kid
        .ok_or_else(|| Refused::Invalid("no key id".into()))?;
    let jwk = keys.find(&kid).ok_or(Refused::UnknownKey)?;
    let key = DecodingKey::from_jwk(jwk).map_err(|e| Refused::Invalid(format!("key: {e}")))?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[settings.aud.as_str()]);
    validation.set_issuer(&[settings.issuer()]);
    validation.set_required_spec_claims(&["exp", "iss", "aud"]);
    validation.validate_nbf = true;
    validation.leeway = LEEWAY_SECONDS;
    let data =
        decode::<Claims>(token, &key, &validation).map_err(|e| Refused::Invalid(e.to_string()))?;
    let email = data.claims.email.trim().to_lowercase();
    if email.is_empty() || !settings.allows(&email) {
        return Err(Refused::NotListed(email));
    }
    Ok(email)
}

/// The team's keys, kept between requests.
#[derive(Default)]
pub struct KeyCache {
    keys: Option<JwkSet>,
    /// Which team the keys belong to: a changed team name drops them.
    team: String,
    fetched: Option<Instant>,
}

impl KeyCache {
    /// Checks a pass, fetching the keys with `fetch` when they are missing, old, or do not
    /// include the pass's key.
    pub fn check(
        &mut self,
        settings: &PhoneSettings,
        token: &str,
        fetch: impl Fn(&PhoneSettings) -> Result<JwkSet, String>,
    ) -> Result<String, Refused> {
        if token.trim().is_empty() {
            return Err(Refused::Missing);
        }
        let stale = self.team != settings.team_name
            || self.fetched.is_none_or(|at| at.elapsed() >= KEYS_MAX_AGE);
        if stale || self.keys.is_none() {
            self.refresh(settings, &fetch)?;
        }
        let keys = self.keys.as_ref().ok_or(Refused::UnknownKey)?;
        match check(settings, keys, token) {
            Err(Refused::UnknownKey)
                if self
                    .fetched
                    .is_none_or(|at| at.elapsed() >= UNKNOWN_KEY_RETRY) =>
            {
                self.refresh(settings, &fetch)?;
                let keys = self.keys.as_ref().ok_or(Refused::UnknownKey)?;
                check(settings, keys, token)
            }
            other => other,
        }
    }

    fn refresh(
        &mut self,
        settings: &PhoneSettings,
        fetch: &impl Fn(&PhoneSettings) -> Result<JwkSet, String>,
    ) -> Result<(), Refused> {
        // Counted as tried even when it fails, so a Cloudflare outage is not asked every request.
        self.fetched = Some(Instant::now());
        let same_team = self.team == settings.team_name;
        self.team = settings.team_name.clone();
        match fetch(settings) {
            Ok(keys) => {
                self.keys = Some(keys);
                Ok(())
            }
            Err(e) => {
                // Old keys of the same team stay usable until Cloudflare answers again.
                if !same_team {
                    self.keys = None;
                }
                crate::service::note(&format!(
                    "Phone access: the sign-in keys were not read: {e}"
                ));
                if self.keys.is_some() {
                    Ok(())
                } else {
                    Err(Refused::UnknownKey)
                }
            }
        }
    }
}

/// The PowerShell that prints the team's keys (read-only, over HTTPS with Windows' own
/// certificate checks).
pub fn fetch_keys_body(settings: &PhoneSettings) -> String {
    format!(
        "$r = Invoke-WebRequest -Uri {} -UseBasicParsing -TimeoutSec 20\n\
         Write-Output ('{KEYS_PREFIX}' + ($r.Content -replace '\\s+', ' '))",
        crate::runner::ps_quote(&settings.certs_url())
    )
}

/// Reads the key set from the script's output.
pub fn parse_keys(output: &str) -> Result<JwkSet, String> {
    let line = output
        .lines()
        .find_map(|l| l.trim().strip_prefix(KEYS_PREFIX))
        .ok_or("no key list in the answer")?;
    let keys: JwkSet =
        serde_json::from_str(line).map_err(|e| format!("the key list is not valid: {e}"))?;
    if keys.keys.is_empty() {
        return Err("the key list is empty".into());
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{encode, EncodingKey, Header};
    use serde::Serialize;
    use std::cell::Cell;

    /// A key made only for these tests; it signs nothing real.
    const TEST_KEY: &[u8] = include_bytes!("../testdata/phone-access-test-key.der");
    const TEST_N: &str = include_str!("../testdata/phone-access-test-key.n");

    fn settings() -> PhoneSettings {
        PhoneSettings {
            enabled: true,
            team_name: "lab-school".into(),
            hostname: "lab.example.org".into(),
            aud: "0123456789abcdef".repeat(4),
            emails: vec!["teacher@example.org".into()],
            ..PhoneSettings::default()
        }
    }

    fn keys(kid: &str) -> JwkSet {
        let json = format!(
            r#"{{"keys":[{{"kid":"{kid}","kty":"RSA","alg":"RS256","use":"sig","e":"AQAB","n":"{}"}}]}}"#,
            TEST_N.trim()
        );
        parse_keys(&format!("noise\n{KEYS_PREFIX}{json}\n")).unwrap()
    }

    #[derive(Serialize)]
    struct TestClaims<'a> {
        aud: Vec<&'a str>,
        iss: &'a str,
        email: &'a str,
        exp: u64,
        nbf: u64,
        iat: u64,
    }

    fn token(kid: &str, aud: &str, iss: &str, email: &str, exp_from_now: i64) -> String {
        let now = jsonwebtoken::get_current_timestamp();
        let claims = TestClaims {
            aud: vec![aud],
            iss,
            email,
            exp: now.saturating_add_signed(exp_from_now),
            nbf: now - 10,
            iat: now - 10,
        };
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some(kid.into());
        let key = EncodingKey::from_rsa_der(TEST_KEY);
        encode(&header, &claims, &key).unwrap()
    }

    #[test]
    fn a_good_pass_is_accepted_and_bad_ones_refused() {
        let s = settings();
        let iss = s.issuer();
        let k = keys("k1");
        let good = token("k1", &s.aud, &iss, "Teacher@Example.org", 3600);
        assert_eq!(check(&s, &k, &good), Ok("teacher@example.org".into()));

        assert_eq!(check(&s, &k, ""), Err(Refused::Missing));
        assert_eq!(
            check(
                &s,
                &k,
                &token("k2", &s.aud, &iss, "teacher@example.org", 3600)
            ),
            Err(Refused::UnknownKey)
        );
        let wrong_aud = token("k1", &"f".repeat(64), &iss, "teacher@example.org", 3600);
        assert!(matches!(
            check(&s, &k, &wrong_aud),
            Err(Refused::Invalid(_))
        ));
        let wrong_iss = token(
            "k1",
            &s.aud,
            "https://other.cloudflareaccess.com",
            "teacher@example.org",
            3600,
        );
        assert!(matches!(
            check(&s, &k, &wrong_iss),
            Err(Refused::Invalid(_))
        ));
        let expired = token("k1", &s.aud, &iss, "teacher@example.org", -3600);
        assert!(matches!(check(&s, &k, &expired), Err(Refused::Invalid(_))));
        let stranger = token("k1", &s.aud, &iss, "someone@example.org", 3600);
        assert_eq!(
            check(&s, &k, &stranger),
            Err(Refused::NotListed("someone@example.org".into()))
        );
        // A changed signature byte breaks it.
        let mut tampered = good.clone().into_bytes();
        let last = tampered.len() - 2;
        tampered[last] = if tampered[last] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(tampered).unwrap();
        assert!(matches!(check(&s, &k, &tampered), Err(Refused::Invalid(_))));
        // An unsigned token ("none") is never accepted.
        let parts: Vec<&str> = good.split('.').collect();
        let none_header = base64::Engine::encode(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD,
            r#"{"alg":"none","kid":"k1"}"#,
        );
        let unsigned = format!("{none_header}.{}.", parts[1]);
        assert!(matches!(check(&s, &k, &unsigned), Err(Refused::Invalid(_))));
    }

    #[test]
    fn keys_are_fetched_once_and_again_for_a_new_key() {
        let s = settings();
        let iss = s.issuer();
        let calls = Cell::new(0);
        let mut cache = KeyCache::default();
        let fetch = |_: &PhoneSettings| {
            calls.set(calls.get() + 1);
            Ok(keys("k1"))
        };
        let good = token("k1", &s.aud, &iss, "teacher@example.org", 3600);
        assert!(cache.check(&s, &good, fetch).is_ok());
        assert!(cache.check(&s, &good, fetch).is_ok());
        assert_eq!(calls.get(), 1);
        // An unknown key right after a fetch does not fetch again (at most every 5 minutes).
        let other = token("k9", &s.aud, &iss, "teacher@example.org", 3600);
        assert_eq!(cache.check(&s, &other, fetch), Err(Refused::UnknownKey));
        assert_eq!(calls.get(), 1);
        // A missing pass never fetches.
        assert_eq!(cache.check(&s, " ", fetch), Err(Refused::Missing));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn a_failed_fetch_refuses() {
        let s = settings();
        let mut cache = KeyCache::default();
        let good = token("k1", &s.aud, &s.issuer(), "teacher@example.org", 3600);
        assert_eq!(
            cache.check(&s, &good, |_| Err("offline".into())),
            Err(Refused::UnknownKey)
        );
        assert!(parse_keys("LABKEYS:{\"keys\":[]}").is_err());
        assert!(parse_keys("nothing").is_err());
    }
}
