//! Parse the fixed columns requested from RPM and Flatpak.

use std::collections::HashMap;

#[derive(Clone, PartialEq, Eq)]
pub struct Rpm<'a> {
    pub name: String,
    pub version: &'a str,
    pub size: Option<u64>,
    pub vendor: &'a str,
}

/// A single RPM may be printed once for every matched file. Identical
/// records agree. Different owners of the same launcher are ambiguous.
pub fn rpm_owners(text: &str) -> HashMap<&str, Rpm<'_>> {
    let mut owners = HashMap::<&str, Option<Rpm>>::new();
    for line in text.lines() {
        let mut fields = line.split('\t');
        let [Some(name), Some(version), Some(arch), Some(size), Some(vendor)] =
            std::array::from_fn(|_| fields.next())
        else {
            continue;
        };
        if ![name, arch, version]
            .iter()
            .all(|s| !s.is_empty() && *s != "(none)")
        {
            continue;
        }
        let rpm = Rpm {
            name: format!("{name}.{arch}"),
            version,
            size: size.parse().ok(),
            vendor: if vendor == "(none)" { "" } else { vendor },
        };
        for path in
            fields.filter(|s| s.starts_with("/usr/share/applications/") && s.ends_with(".desktop"))
        {
            owners
                .entry(path)
                .and_modify(|prev| {
                    if prev.as_ref() != Some(&rpm) {
                        *prev = None
                    }
                })
                .or_insert_with(|| Some(rpm.clone()));
        }
    }
    owners
        .into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        .collect()
}

/// PackageKit v1 returns name;epoch:version-release;architecture;repository.
/// Compare the full identity, treating an omitted epoch as zero.
pub fn matches_rpm(package: &str, version: &str, id: &str) -> bool {
    let Some((name, arch)) = package.rsplit_once('.') else {
        return false;
    };
    let mut fields = id.split(';');
    let [Some(n), Some(v), Some(a), Some(repo)] = std::array::from_fn(|_| fields.next()) else {
        return false;
    };
    fn evr(s: &str) -> &str {
        s.strip_prefix("0:").unwrap_or(s)
    }
    fields.next().is_none()
        && n == name
        && a == arch
        && evr(v) == evr(version)
        && !repo.is_empty()
        && !id.chars().any(char::is_control)
}

pub fn rpm_candidate(package: &str, version: &str) -> bool {
    let Some((name, arch)) = package.rsplit_once('.') else {
        return false;
    };
    let Some((ver, release)) = version.split_once('-') else {
        return false;
    };
    let simple = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_+.-~^".contains(&c))
    };
    let ver = if let Some((epoch, v)) = ver.split_once(':') {
        if epoch.parse::<u32>().is_err() {
            return false;
        }
        v
    } else {
        ver
    };
    name.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && [name, arch, ver, release].into_iter().all(simple)
}

pub struct Flatpak<'a> {
    pub id: &'a str,
    pub reference: String,
    pub name: &'a str,
    pub version: &'a str,
}

fn component(s: &str) -> bool {
    s.as_bytes()
        .first()
        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}

pub fn flatpak_row(line: &str) -> Option<Flatpak<'_>> {
    let mut fields = line.split('\t');
    let id = fields.next()?.trim();
    let arch = fields.next()?.trim();
    let branch = fields.next()?.trim();
    let version = fields.next()?.trim();
    let name = fields.next()?.trim();
    if fields.next().is_some()
        || id.split('.').count() < 3
        || !id.split('.').all(component)
        || !component(arch)
        || !component(branch)
    {
        return None;
    }
    Some(Flatpak {
        id,
        reference: format!("app/{id}/{arch}/{branch}"),
        name: if name.is_empty() { id } else { name },
        version: if version.is_empty() { branch } else { version },
    })
}

impl Flatpak<'_> {
    /// The numeric info output provides bytes without rounding to MB.
    pub fn details<'a>(&self, info: &'a str) -> Option<(&'a str, u64)> {
        let mut fields = info.split_ascii_whitespace();
        if fields.next()? != self.reference {
            return None;
        }
        let hash = fields.next()?;
        let bytes = fields.next()?.parse().ok()?;
        (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && fields.next().is_none())
            .then_some((hash, bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpm_requires_one_exact_owner_and_preserves_unknown_size() {
        let a = "/usr/share/applications/a.desktop";
        let b = "/usr/share/applications/b.desktop";
        let c = "/usr/share/applications/c.desktop";
        let text=format!("studio\t3-1\tx86_64\t123\tWorks\t{a}\t{b}\nstudio\t3-1\tx86_64\t123\tWorks\t{a}\t{b}\nother\t1-1\tnoarch\t(none)\t(none)\t{b}\t{c}");
        let owners = rpm_owners(&text);
        assert_eq!(owners[a].size, Some(123));
        assert_eq!(owners[a].name, "studio.x86_64");
        assert!(!owners.contains_key(b));
        assert_eq!(owners[c].size, None);
        assert!(!owners.contains_key("a.desktop"));
    }

    #[test]
    fn rpm_identity_checks_architecture_epoch_and_full_release() {
        let pkg = "org.editor.x86_64";
        assert!(rpm_candidate(pkg, "2:3.1-1.fc41"));
        assert!(matches_rpm(
            pkg,
            "3-1",
            "org.editor;0:3-1;x86_64;installed:updates"
        ));
        for id in [
            "org.editor;3-1;i686;installed",
            "org.editor;1:3-1;x86_64;installed",
            "org.editor;3-1;x86_64;installed;other",
            "editor;3-1;x86_64;installed",
        ] {
            assert!(!matches_rpm(pkg, "3-1", id));
        }
        for name in ["*.x86_64", "x;foo.x86_64", "-x.x86_64", "app"] {
            assert!(!rpm_candidate(name, "3-1"));
        }
        assert!(!rpm_candidate(pkg, "3"));
    }

    #[test]
    fn exact_flatpak_reference_and_commit_are_required() {
        assert!(flatpak_row("org.example.Editor\tx86_64\tstable").is_none());
        let app = flatpak_row("org.example.Editor\tx86_64\tstable\t3.1\tText Editor").unwrap();
        assert_eq!(app.reference, "app/org.example.Editor/x86_64/stable");
        let hash = "a".repeat(64);
        let reply = format!("{} {hash} 1234567\n", app.reference);
        assert_eq!(app.details(&reply), Some((hash.as_str(), 1234567)));
        for bad in [
            reply.replace("stable", "beta"),
            reply.replace("app/", "runtime/"),
            reply.replace("1234567", "1.2 MB"),
            reply.replace(&hash, "abc"),
        ] {
            assert_eq!(app.details(&bad), None);
        }
        for bad in [
            "--all",
            "org.example.Foo/other",
            "org.example.test --unused",
            "../tool",
            "runtime/foo",
        ] {
            assert!(flatpak_row(&format!("{bad}\tx86_64\tstable\t1\tApp")).is_none());
        }
        assert!(flatpak_row("org.example.Tool\taarch64\tbeta\t\tTool").is_some());
    }
}
