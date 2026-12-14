//! Parser for freedesktop `.desktop` entries, used to classify Linux processes as
//! Applications (PLAN §5.3).
//!
//! The native Linux platform reads every `*.desktop` file under `/usr/share/applications`
//! and `~/.local/share/applications`, parses them here and collects the program names
//! their `Exec=` (and `TryExec=`) lines launch. A process whose executable's file name is
//! in that set is listed under Applications; everything else is Background. This is the
//! M1 heuristic (narrower than "has a DISPLAY", which every child of a terminal has); M5
//! refines it with window ownership.
//!
//! Only the `[Desktop Entry]` group counts; actions (`[Desktop Action …]`) are other
//! launch lines of the same app. Entries that are not `Type=Application`, or are hidden
//! (`Hidden=true`, `NoDisplay=true`), are not user-facing launchers and are skipped.

use std::collections::HashSet;

/// The parts of a desktop entry the classifier needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    /// Default display name and icon, excluding secondary actions.
    pub name: Option<String>,
    pub icon: Option<String>,
    /// The program `Exec=` launches, as a file name (`firefox`, not `/usr/bin/firefox`).
    pub exec_program: Option<String>,
    /// The program `TryExec=` names, as a file name.
    pub try_exec_program: Option<String>,
    /// `Type=Application`.
    pub is_application: bool,
    /// `Hidden=true` or `NoDisplay=true`.
    pub hidden: bool,
}

impl DesktopEntry {
    /// Whether this entry is a visible application launcher.
    pub fn is_launcher(&self) -> bool {
        self.is_application && !self.hidden
    }
}

/// Parse a `.desktop` file. `None` if it has no `[Desktop Entry]` group.
pub fn parse_desktop_entry(text: &str) -> Option<DesktopEntry> {
    let mut entry = DesktopEntry::default();
    let mut in_main_group = false;
    let mut saw_main_group = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_main_group = line == "[Desktop Entry]";
            saw_main_group |= in_main_group;
            continue;
        }
        if !in_main_group {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Icon" if !value.is_empty() => entry.icon = Some(value.into()),
            "Name" if !value.is_empty() => entry.name = Some(value.into()),
            "Type" => entry.is_application = value == "Application",
            "Exec" => entry.exec_program = exec_program(value),
            "TryExec" => entry.try_exec_program = program_file_name(value),
            "Hidden" | "NoDisplay" if value.eq_ignore_ascii_case("true") => entry.hidden = true,
            _ => {}
        }
    }
    saw_main_group.then_some(entry)
}

/// The program an `Exec=` value runs, as a file name: the first word, unquoted, skipping a
/// leading `env` and its `NAME=value` assignments (`env GDK_BACKEND=x11 /opt/app/bin/app
/// %U` → `app`). `None` for an empty line.
pub fn exec_program(exec: &str) -> Option<String> {
    let mut words = exec_words(exec).into_iter().peekable();
    if words
        .peek()
        .is_some_and(|w| program_file_name(w).as_deref() == Some("env"))
    {
        words.next();
        while words
            .peek()
            .is_some_and(|w| w.contains('=') && !w.starts_with('/'))
        {
            words.next();
        }
    }
    words.next().and_then(|w| program_file_name(&w))
}

/// The program names a set of desktop entries launch (visible launchers only).
pub fn launcher_programs<'a>(
    entries: impl IntoIterator<Item = &'a DesktopEntry>,
) -> HashSet<String> {
    let mut names = HashSet::new();
    for entry in entries.into_iter().filter(|e| e.is_launcher()) {
        names.extend(entry.exec_program.iter().cloned());
        names.extend(entry.try_exec_program.iter().cloned());
    }
    names
}

/// The last path component of `path` (`/usr/bin/gedit` → `gedit`); `None` if empty.
pub fn program_file_name(path: &str) -> Option<String> {
    let name = path.trim().rsplit('/').next().unwrap_or("");
    (!name.is_empty()).then(|| name.to_string())
}

/// Split an `Exec=` value into words, honouring double quotes and backslash escapes
/// inside them (the Desktop Entry spec's quoting rules).
fn exec_words(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_quotes = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            '\\' if in_quotes => {
                if let Some(escaped) = chars.next() {
                    word.push(escaped);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// The configured login setting, independent of whether the launcher has a
/// menu icon or satisfies this session's OnlyShowIn / TryExec conditions.
pub struct Autostart<'a> {
    pub name: &'a str,
    pub command: String,
    pub enabled: bool,
    source: &'a str,
    end: usize,
    hidden: Option<Field<'a>>,
    gnome: Option<Field<'a>>,
}

#[derive(Clone, Copy)]
struct Field<'a> {
    start: usize,
    value: &'a str,
}
struct Group<'a> {
    fields: std::collections::HashMap<&'a str, Field<'a>>,
    end: usize,
}

fn main_group(text: &str) -> Option<Group<'_>> {
    let mut fields = std::collections::HashMap::new();
    let mut in_group = false;
    let mut seen = false;
    let mut end = text.len();
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim();
        if line.starts_with('[') {
            if in_group {
                end = offset;
            }
            in_group = line == "[Desktop Entry]";
            if in_group && seen {
                return None;
            }
            seen |= in_group;
        } else if in_group && !line.is_empty() && !line.starts_with('#') {
            let (key, value) = line.split_once('=')?;
            let value = value.trim();
            let start = offset + raw.trim_end().len() - value.len();
            if fields.insert(key.trim(), Field { start, value }).is_some() {
                return None;
            }
        }
        offset += raw.len();
    }
    seen.then_some(Group { fields, end })
}

/// A higher-priority file may contain only a Hidden flag and no launcher.
pub fn masks_autostart(text: &str) -> bool {
    main_group(text).is_some_and(|g| {
        g.fields
            .get("Hidden")
            .is_some_and(|field| field.value == "true")
    })
}

pub fn autostart(text: &str) -> Option<Autostart<'_>> {
    let Group { fields, end } = main_group(text)?;
    if fields.get("Type")?.value != "Application" {
        return None;
    }
    let name = fields.get("Name")?.value;
    let command = exec_words(fields.get("Exec")?.value).into_iter().next()?;
    if name.is_empty() || command.is_empty() {
        return None;
    }
    let hidden = fields.get("Hidden").copied();
    let gnome = fields.get("X-GNOME-Autostart-enabled").copied();
    let visible = !hidden.map_or("false", |f| f.value).parse::<bool>().ok()?;
    let allowed = gnome.map_or("true", |f| f.value).parse::<bool>().ok()?;
    Some(Autostart {
        name,
        command,
        enabled: visible && allowed,
        source: text,
        end,
        hidden,
        gnome,
    })
}

impl Autostart<'_> {
    /// Only replace the values of existing login flags. Preserve desktop
    /// actions, comments, translated names and the original line endings.
    pub fn changed(&self, enabled: bool) -> String {
        let mut result = self.source.to_owned();
        if self.enabled == enabled {
            return result;
        }
        if !enabled && self.hidden.is_none() {
            let nl = if self.source.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            let prefix = if self.source[..self.end].ends_with('\n') {
                ""
            } else {
                nl
            };
            result.insert_str(self.end, &format!("{prefix}Hidden=true{nl}"));
        }
        let mut flags = Vec::new();
        if let Some(hidden) = self.hidden {
            flags.push((hidden, !enabled));
        }
        if enabled {
            if let Some(gnome) = self.gnome {
                flags.push((gnome, true));
            }
        }
        flags.sort_by_key(|(field, _)| field.start);
        for (Field { start, value }, set) in flags.into_iter().rev() {
            result.replace_range(
                start..start + value.len(),
                if set { "true" } else { "false" },
            );
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIREFOX: &str = "\
[Desktop Entry]
Version=1.0
Name=Firefox Web Browser
Exec=/usr/lib/firefox/firefox %u
TryExec=firefox
Terminal=false
Type=Application
Icon=firefox

[Desktop Action new-window]
Name=Open a New Window
Exec=/usr/lib/firefox/firefox-bin -new-window
";

    #[test]
    fn reads_the_main_group_only() {
        let entry = parse_desktop_entry(FIREFOX).expect("has a main group");
        assert_eq!(entry.exec_program.as_deref(), Some("firefox"));
        assert_eq!(entry.try_exec_program.as_deref(), Some("firefox"));
        assert!(entry.is_launcher());
    }

    #[test]
    fn quoted_paths_and_env_prefixes_name_the_real_program() {
        assert_eq!(
            exec_program("\"/opt/My App/bin/my app\" --flag %F").as_deref(),
            Some("my app")
        );
        assert_eq!(
            exec_program("env GDK_BACKEND=x11 BAMF=1 /opt/app/bin/app %U").as_deref(),
            Some("app")
        );
        assert_eq!(
            exec_program("/usr/bin/env FOO=1 code --new-window").as_deref(),
            Some("code")
        );
        assert_eq!(
            exec_program("\"a \\\"b\\\"\" x").as_deref(),
            Some("a \"b\"")
        );
        assert_eq!(exec_program("   "), None);
    }

    #[test]
    fn hidden_and_non_application_entries_are_not_launchers() {
        let hidden =
            parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=helper\nNoDisplay=true\n")
                .expect("parses");
        assert!(!hidden.is_launcher());
        let link = parse_desktop_entry("[Desktop Entry]\nType=Link\nURL=https://example.com\n")
            .expect("parses");
        assert!(!link.is_launcher());
        assert_eq!(parse_desktop_entry("[Other]\nExec=x\n"), None);
        assert_eq!(parse_desktop_entry(""), None);
    }

    #[test]
    fn launcher_programs_collects_exec_and_try_exec() {
        let firefox = parse_desktop_entry(FIREFOX).expect("parses");
        let gedit = parse_desktop_entry(
            "[Desktop Entry]\nType=Application\nExec=gedit %U\nTryExec=gedit-wrapper\n",
        )
        .expect("parses");
        let hidden =
            parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=daemon\nHidden=true\n")
                .expect("parses");
        let names = launcher_programs([&firefox, &gedit, &hidden]);
        let mut sorted: Vec<_> = names.into_iter().collect();
        sorted.sort();
        assert_eq!(sorted, vec!["firefox", "gedit", "gedit-wrapper"]);
        assert_eq!(program_file_name("/usr/bin/").as_deref(), None);
        assert_eq!(program_file_name("bash").as_deref(), Some("bash"));
    }
}

#[test]
fn startup_flags_are_distinct_from_menu_visibility() {
    let text="[Desktop Entry]\nType=Application\nName=Clock\nNoDisplay=true\nExec=/usr/bin/clock -s\n[Desktop Action Test]\nHidden=true\n";
    let entry = autostart(text).unwrap();
    assert!(entry.enabled);
    assert_eq!(entry.name, "Clock");
    assert_eq!(entry.command, "/usr/bin/clock");
    assert_eq!(
        entry.changed(false),
        text.replace(
            "[Desktop Action Test]",
            "Hidden=true\n[Desktop Action Test]"
        )
    );
}

#[test]
fn startup_preserves_comments_line_endings_and_desktop_conditions() {
    let text="# note\r\n[Desktop Entry]\r\nType=Application\r\nName=Job\r\nExec=\"/opt/My Job\" --start\r\nHidden = true\r\nOnlyShowIn=GNOME;\r\nX-GNOME-Autostart-enabled=false";
    let entry = autostart(text).unwrap();
    assert!(!entry.enabled);
    assert_eq!(entry.command, "/opt/My Job");
    let changed = entry.changed(true);
    assert_eq!(
        changed,
        text.replace("Hidden = true", "Hidden = false")
            .replace("enabled=false", "enabled=true")
    );
    assert!(autostart(&changed).unwrap().enabled);
    for extra in [
        "Hidden=false",
        "[Desktop Entry]",
        "Exec=other",
        "X-GNOME-Autostart-enabled=maybe",
    ] {
        assert!(autostart(&format!("{text}\n{extra}")).is_none());
    }
}
