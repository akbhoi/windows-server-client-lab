//! Input checks done before anything is saved or run.

/// Same rule as Set-LabWebFilter.ps1: labels of letters, digits and inner hyphens,
/// at least two labels (example.com). The last label may not be all digits, so an IP
/// address is refused: the DNS filter only sees names, an address in a list does nothing.
pub fn is_valid_domain(name: &str) -> bool {
    let labels: Vec<&str> = name.split('.').collect();
    if labels.len() < 2
        || labels
            .last()
            .is_some_and(|tld| tld.chars().all(|c| c.is_ascii_digit()))
    {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    })
}

/// Turns the text of a site list into clean domain names.
/// Accepts pasted addresses like "https://www.Example.com/page" and comments after '#'.
/// Returns the cleaned list and the lines that are not valid.
pub fn parse_site_list(text: &str) -> (Vec<String>, Vec<String>) {
    let mut good = Vec::new();
    let mut bad = Vec::new();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut name = line.to_ascii_lowercase();
        for prefix in ["https://", "http://"] {
            if let Some(rest) = name.strip_prefix(prefix) {
                name = rest.to_string();
            }
        }
        if let Some(cut) = name.find(['/', '?', ':']) {
            name.truncate(cut);
        }
        let name = name.trim_end_matches('.').to_string();
        if is_valid_domain(&name) {
            if !good.contains(&name) {
                good.push(name);
            }
        } else {
            bad.push(raw.trim().to_string());
        }
    }
    (good, bad)
}

/// A path rule for AppLocker: must start with an AppLocker path variable such as
/// %PROGRAMFILES% or %SYSTEM32%, so that a typo can never allow "everything".
pub fn is_valid_applocker_path(path: &str) -> bool {
    const VARS: [&str; 5] = [
        "%PROGRAMFILES%\\",
        "%WINDIR%\\",
        "%SYSTEM32%\\",
        "%OSDRIVE%\\",
        "%REMOVABLE%\\",
    ];
    let upper = path.to_ascii_uppercase();
    let rest = VARS.iter().find_map(|v| upper.strip_prefix(v));
    match rest {
        // Only wildcards and backslashes after the variable (e.g. %OSDRIVE%\*\*) would allow everything.
        Some(rest) => {
            !rest.chars().all(|c| c == '*' || c == '\\') && !path.contains(['"', '<', '>', '|'])
        }
        None => false,
    }
}

pub fn non_empty_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// "1.1.1.3, 1.0.0.3" -> ["1.1.1.3", "1.0.0.3"]
pub fn split_list(text: &str) -> Vec<String> {
    text.split([',', ';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

pub fn is_ipv4(text: &str) -> bool {
    text.parse::<std::net::Ipv4Addr>().is_ok()
}

/// True if `ip` lies in `cidr` (for example 192.168.10.107 in 192.168.10.96/27).
pub fn in_subnet(ip: &str, cidr: &str) -> bool {
    let Ok(ip) = ip.parse::<std::net::Ipv4Addr>() else {
        return false;
    };
    let Some((net, bits)) = cidr.split_once('/') else {
        return false;
    };
    let (Ok(net), Ok(bits)) = (net.parse::<std::net::Ipv4Addr>(), bits.parse::<u32>()) else {
        return false;
    };
    if bits > 32 {
        return false;
    }
    let mask = u32::MAX.checked_shl(32 - bits).unwrap_or(0);
    u32::from(ip) & mask == u32::from(net) & mask
}

/// Windows computer and account names: letters, digits and hyphens, 1-15 characters.
pub fn is_simple_name(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A time of day as `HH:MM` on the 24-hour clock ("16:00", "07:30").
pub fn is_clock_time(text: &str) -> bool {
    let Some((h, m)) = text.split_once(':') else {
        return false;
    };
    let two_digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
    two_digits(h)
        && two_digits(m)
        && h.parse::<u8>().is_ok_and(|h| h < 24)
        && m.parse::<u8>().is_ok_and(|m| m < 60)
}

/// A Store app package name or an optional part (capability) name for the Windows apps
/// list, as Get-AppxPackage / Get-WindowsCapability show it: letters, digits, `.`, `-`, `_`,
/// and `*` for any text, but not only `*` and `.`.
pub fn is_windows_app_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '*'))
        && text.chars().any(|c| c.is_ascii_alphanumeric())
}

/// Shortest student password. The Accounts step gives the student group its own password policy
/// (no complexity, MinPasswordLength 4 in `Set-LabStudentPasswordPolicy`), so e.g. "password" works.
pub const STUDENT_PASSWORD_MIN: usize = 4;

/// The student password: only a minimum length (see `STUDENT_PASSWORD_MIN`).
pub fn student_password_problem(password: &str) -> Option<&'static str> {
    if password.chars().count() < STUDENT_PASSWORD_MIN {
        return Some("at least 4 characters");
    }
    None
}

/// Domain passwords: at least 7 characters and three of the four character kinds.
pub fn password_problem(password: &str) -> Option<&'static str> {
    if password.chars().count() < 7 {
        return Some("at least 7 characters");
    }
    let kinds = [
        password.chars().any(|c| c.is_lowercase()),
        password.chars().any(|c| c.is_uppercase()),
        password.chars().any(|c| c.is_ascii_digit()),
        password.chars().any(|c| !c.is_alphanumeric()),
    ];
    if kinds.iter().filter(|k| **k).count() < 3 {
        return Some("three of: small letter, capital letter, number, symbol");
    }
    None
}

/// Lab PC names typed by the user: "LAB-01, LAB-07" -> checked list.
pub fn parse_pc_names(text: &str, prefix: &str, count: u32) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for item in split_list(text) {
        let upper = item.to_ascii_uppercase();
        let number = upper
            .strip_prefix(&prefix.to_ascii_uppercase())
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|n| *n >= 1 && *n <= count);
        match number {
            Some(n) => names.push(format!("{prefix}{n:02}")),
            None => {
                return Err(format!(
                    "\"{item}\" is not a lab PC name ({prefix}01 ... {prefix}{count:02})"
                ))
            }
        }
    }
    Ok(names)
}

/// A path inside the Software share, as the Software page stores it (`LibreOffice\libreoffice.msi`):
/// relative, no drive or leading slash, no `.` or `..` parts, so a copy can never land outside
/// the share. Same rule as `Import-LabInstaller.ps1`.
pub fn is_share_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(':')
        && !path.starts_with(['\\', '/'])
        && path
            .split(['\\', '/'])
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Longest printer share name the Printers page accepts.
pub const SHARE_NAME_MAX: usize = 80;

/// A printer share name: letters, digits, dot, dash and underscore, 1-80 characters, so the
/// share path `\\SERVER01\<name>` needs no quotes. Same rule as `Set-LabPrinter.ps1 -Action Share`.
pub fn is_printer_share_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= SHARE_NAME_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_times() {
        for ok in ["00:00", "07:30", "16:00", "23:59"] {
            assert!(is_clock_time(ok), "{ok}");
        }
        for bad in [
            "", "7:30", "24:00", "12:60", "12-00", "12:5", "ab:cd", "12:00:00", " 12:00",
        ] {
            assert!(!is_clock_time(bad), "{bad}");
        }
    }

    #[test]
    fn subnets() {
        assert!(in_subnet("192.168.10.107", "192.168.10.96/27"));
        assert!(in_subnet("192.168.10.139", "192.168.10.128/28"));
        assert!(!in_subnet("192.168.10.144", "192.168.10.128/28"));
        assert!(!in_subnet("192.168.11.107", "192.168.10.96/27"));
        assert!(in_subnet("10.0.0.1", "0.0.0.0/0"));
        assert!(in_subnet("10.0.0.1", "10.0.0.1/32"));
        assert!(!in_subnet("10.0.0.1", "10.0.0.0/33"));
        assert!(!in_subnet("x", "10.0.0.0/8"));
    }

    #[test]
    fn domains() {
        assert!(is_valid_domain("khanacademy.org"));
        assert!(is_valid_domain("ka-cs-scratchpad-audio.s3.amazonaws.com"));
        assert!(is_valid_domain("x.com"));
        assert!(!is_valid_domain("localhost"));
        assert!(!is_valid_domain("-bad.com"));
        assert!(!is_valid_domain("bad..com"));
        assert!(!is_valid_domain("Bad.com"));
        assert!(!is_valid_domain("a b.com"));
        assert!(!is_valid_domain("192.168.10.10"));
        assert!(is_valid_domain("1.1.1.example"));
    }

    #[test]
    fn site_list_cleanup() {
        let (good, bad) = parse_site_list("# comment\nhttps://www.Example.com/page?x=1\nkhanacademy.org # Khan\n\nnot a site\nexample.org.\nwww.example.com\n");
        assert_eq!(
            good,
            vec!["www.example.com", "khanacademy.org", "example.org"]
        );
        assert_eq!(bad, vec!["not a site"]);
    }

    #[test]
    fn default_site_lists_are_valid() {
        for text in [
            crate::config::DEFAULT_ALLOWED_SITES,
            crate::config::DEFAULT_BLOCKED_SITES,
        ] {
            let (good, bad) = parse_site_list(text);
            assert!(bad.is_empty(), "{bad:?}");
            assert!(!good.is_empty());
        }
    }

    #[test]
    fn applocker_paths() {
        assert!(is_valid_applocker_path("%PROGRAMFILES%\\LibreOffice\\*"));
        assert!(is_valid_applocker_path("%SYSTEM32%\\cmd.exe"));
        assert!(is_valid_applocker_path("%programfiles%\\Python*\\*"));
        assert!(!is_valid_applocker_path("C:\\Program Files\\*"));
        assert!(!is_valid_applocker_path("%PROGRAMFILES%\\*"));
        assert!(!is_valid_applocker_path("*"));
        assert!(!is_valid_applocker_path("%OSDRIVE%\\*\\*"));
        assert!(!is_valid_applocker_path("%WINDIR%\\"));
        let programs: crate::config::AllowedPrograms =
            serde_json::from_str(crate::config::DEFAULT_PROGRAMS_JSON).unwrap();
        for path in programs
            .allowed_program_folders
            .iter()
            .chain(&programs.blocked_windows_tools)
        {
            assert!(is_valid_applocker_path(path), "{path}");
        }
    }

    #[test]
    fn passwords() {
        assert!(password_problem("short1A").is_none());
        assert!(password_problem("abc").is_some());
        assert!(password_problem("alllowercase").is_some());
        assert!(password_problem("Lab#Seat2026").is_none());
        assert!(password_problem("password").is_some());
        assert!(student_password_problem("password").is_none());
        assert!(student_password_problem("abc").is_some());
        assert_eq!(STUDENT_PASSWORD_MIN, 4);
    }

    #[test]
    fn pc_names() {
        assert_eq!(
            parse_pc_names("lab-7, LAB-01", "LAB-", 39).unwrap(),
            vec!["LAB-07", "LAB-01"]
        );
        assert!(parse_pc_names("LAB-40", "LAB-", 39).is_err());
        assert!(parse_pc_names("PC-1", "LAB-", 39).is_err());
        assert!(parse_pc_names("", "LAB-", 39).unwrap().is_empty());
    }

    #[test]
    fn simple_checks() {
        assert!(is_ipv4("192.168.10.10"));
        assert!(!is_ipv4("192.168.10"));
        assert!(is_simple_name("SERVER01", 15));
        assert!(!is_simple_name("SERVER 01", 15));
        assert_eq!(split_list("1.1.1.3, 1.0.0.3"), vec!["1.1.1.3", "1.0.0.3"]);
    }

    #[test]
    fn windows_app_names() {
        assert!(is_windows_app_name("Microsoft.BingNews"));
        assert!(is_windows_app_name("king.com.*"));
        assert!(is_windows_app_name("Hello.Face.*"));
        assert!(is_windows_app_name("4DF9E0F8.Netflix"));
        for bad in [
            "",
            "*",
            "*.*",
            "Microsoft BingNews",
            "a;rm",
            "Bing'News",
            "x~~~~0.0.1.0",
        ] {
            assert!(!is_windows_app_name(bad), "{bad}");
        }
        assert!(!is_windows_app_name(&"a".repeat(129)));
    }

    #[test]
    fn share_paths_stay_inside_the_share() {
        assert!(is_share_relative_path(r"LibreOffice\libreoffice.msi"));
        assert!(is_share_relative_path("Office/setup.exe"));
        assert!(is_share_relative_path("setup.exe"));
        for bad in [
            "",
            r"C:\temp\setup.exe",
            r"\\server\share\a.msi",
            r"\a.msi",
            r"..\a.msi",
            r"A\..\..\a.msi",
            r"A\\a.msi",
            r".\a.msi",
        ] {
            assert!(!is_share_relative_path(bad), "{bad}");
        }
    }

    #[test]
    fn printer_share_names() {
        assert!(is_printer_share_name("LabPrinter"));
        assert!(is_printer_share_name("Lab_Printer-2.colour"));
        assert!(!is_printer_share_name(""));
        assert!(!is_printer_share_name("Lab Printer"));
        assert!(!is_printer_share_name("Lab\\Printer"));
        assert!(!is_printer_share_name("Drucker\u{e4}"));
        assert!(!is_printer_share_name(&"a".repeat(SHARE_NAME_MAX + 1)));
        assert!(is_printer_share_name(&"a".repeat(SHARE_NAME_MAX)));
    }
}
