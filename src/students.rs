//! Student configuration (Settings, Students): classes, their sections and how many students
//! each section has. Stored flat in lab.json as `Sections` ("9 A", "9 B", "10 A") and
//! `ClassSizes`, which is what Lab Client and the seat plans use: the class is everything
//! before the last space, the section the word after it. Student names are never stored.

use crate::client_link;
use std::collections::BTreeMap;

/// "9 A" -> ("9", "A"); "Class 10 B" -> ("Class 10", "B"); "Sports" -> ("Sports", "").
pub fn split(entry: &str) -> (&str, &str) {
    entry.trim().rsplit_once(' ').unwrap_or((entry.trim(), ""))
}

/// The classes in the order they first appear, each with its entries ("9 A", "9 B").
pub fn group(sections: &[String]) -> Vec<(String, Vec<String>)> {
    let mut classes: Vec<(String, Vec<String>)> = Vec::new();
    for entry in sections {
        let (class, _) = split(entry);
        match classes.iter_mut().find(|(c, _)| c == class) {
            Some((_, entries)) => entries.push(entry.clone()),
            None => classes.push((class.to_string(), vec![entry.clone()])),
        }
    }
    classes
}

fn check_class(class: &str) -> Result<(), String> {
    if class.is_empty() {
        return Err("Write the class, for example 9.".into());
    }
    if !class
        .chars()
        .all(|c| c.is_alphanumeric() || c == ' ' || c == '-')
    {
        return Err("A class has letters, digits, spaces and hyphens only.".into());
    }
    Ok(())
}

fn check_section(section: &str) -> Result<(), String> {
    if section.is_empty() {
        return Err("Write the section, for example A.".into());
    }
    if !section.chars().all(|c| c.is_alphanumeric() || c == '-') {
        return Err("A section is one word: letters, digits and hyphens.".into());
    }
    Ok(())
}

/// Adds `section` to `class` (a new class when there is none yet), after the class's other
/// sections. Returns the new entry ("9 C").
pub fn add_section(
    sections: &mut Vec<String>,
    class: &str,
    section: &str,
) -> Result<String, String> {
    let (class, section) = (class.trim(), section.trim());
    check_class(class)?;
    check_section(section)?;
    let entry = format!("{class} {section}");
    if !client_link::is_section(&entry) {
        return Err(format!(
            "\"{entry}\" is too long: class and section together are at most 12 characters."
        ));
    }
    if sections.iter().any(|s| s.eq_ignore_ascii_case(&entry)) {
        return Err(format!("{entry} is already in the list."));
    }
    let after = sections.iter().rposition(|s| split(s).0 == class);
    match after {
        Some(i) => sections.insert(i + 1, entry.clone()),
        None => sections.push(entry.clone()),
    }
    Ok(entry)
}

/// Removes one entry ("9 B") and its student count.
pub fn remove_section(sections: &mut Vec<String>, sizes: &mut BTreeMap<String, u8>, entry: &str) {
    sections.retain(|s| s != entry);
    sizes.remove(entry);
}

/// Removes a class with all its sections and their student counts.
pub fn remove_class(sections: &mut Vec<String>, sizes: &mut BTreeMap<String, u8>, class: &str) {
    sections.retain(|s| split(s).0 != class);
    sizes.retain(|s, _| split(s).0 != class);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn entries_split_into_class_and_section() {
        assert_eq!(split("9 A"), ("9", "A"));
        assert_eq!(split(" Class 10 B "), ("Class 10", "B"));
        assert_eq!(split("Sports"), ("Sports", ""));
        let classes = group(&list(&["9 A", "10 A", "9 B"]));
        assert_eq!(
            classes,
            vec![
                ("9".to_string(), list(&["9 A", "9 B"])),
                ("10".to_string(), list(&["10 A"])),
            ]
        );
    }

    #[test]
    fn sections_and_classes_are_added_and_removed() {
        let mut sections = list(&["9 A", "10 A"]);
        let mut sizes = BTreeMap::from([("9 A".to_string(), 40u8), ("10 A".to_string(), 35)]);
        assert_eq!(add_section(&mut sections, "9", "B").unwrap(), "9 B");
        assert_eq!(sections, list(&["9 A", "9 B", "10 A"]));
        assert!(add_section(&mut sections, "9", "b").is_err());
        assert!(add_section(&mut sections, "9", "").is_err());
        assert!(add_section(&mut sections, "", "A").is_err());
        assert!(add_section(&mut sections, "9", "A B").is_err());
        assert!(add_section(&mut sections, "9/1", "A").is_err());
        assert!(add_section(&mut sections, "A very long class", "A").is_err());
        assert_eq!(add_section(&mut sections, "11", "A").unwrap(), "11 A");
        assert_eq!(sections, list(&["9 A", "9 B", "10 A", "11 A"]));
        remove_section(&mut sections, &mut sizes, "9 A");
        assert_eq!(sections, list(&["9 B", "10 A", "11 A"]));
        assert!(!sizes.contains_key("9 A"));
        remove_class(&mut sections, &mut sizes, "10");
        assert_eq!(sections, list(&["9 B", "11 A"]));
        assert!(sizes.is_empty());
    }
}
