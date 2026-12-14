//! Match system launchers to installed Debian packages without guessing ownership.

use std::collections::HashMap;

pub struct Package<'a> {
    pub id: &'a str,
    pub version: &'a str,
    pub bytes: Option<u64>,
    pub removable: bool,
}

pub struct Packages<'a> {
    owners: HashMap<&'a str, Option<&'a str>>,
    installed: HashMap<&'a str, Option<Package<'a>>>,
}

pub fn valid_id(id: &str) -> bool {
    let simple = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    let (name, arch) = id.split_once(':').map_or((id, None), |(n, a)| (n, Some(a)));
    name.len() >= 2
        && simple(name.as_bytes()[0])
        && name
            .bytes()
            .all(|c| simple(c) || matches!(c, b'+' | b'-' | b'.'))
        && arch.is_none_or(|a| {
            !matches!(a, "any" | "native" | "")
                && simple(a.as_bytes()[0])
                && a.bytes().all(|c| simple(c) || c == b'-')
        })
}

impl<'a> Packages<'a> {
    pub fn parse(owners: &'a str, status: &'a str) -> Self {
        let mut paths = HashMap::new();
        for line in owners.lines() {
            let Some((id, path)) = line.split_once(": ") else {
                continue;
            };
            paths
                .entry(path)
                .and_modify(|x| *x = None)
                .or_insert_with(|| valid_id(id).then_some(id));
        }
        let mut installed = HashMap::new();
        for line in status.lines() {
            let mut fields = line.split('\t');
            let Some(id) = fields.next() else { continue };
            let info = (|| {
                if fields.next()? != "installed" {
                    return None;
                }
                let version = fields.next()?;
                let bytes = fields
                    .next()?
                    .parse::<u64>()
                    .ok()
                    .and_then(|n| n.checked_mul(1024));
                let removable = !version.is_empty()
                    && matches!(fields.next(), Some("" | "no"))
                    && matches!(fields.next(), Some("" | "no"))
                    && matches!(fields.next(), Some("optional" | "extra"))
                    && fields.next() == Some("install")
                    && fields.next().is_none();
                Some(Package {
                    id,
                    version,
                    bytes,
                    removable,
                })
            })();
            installed
                .entry(id)
                .and_modify(|x| *x = None)
                .or_insert(info);
        }
        Self {
            owners: paths,
            installed,
        }
    }
    pub fn owner(&self, path: &str) -> Option<&Package<'a>> {
        let id = self.owners.get(path)?.as_ref()?;
        self.installed.get(id)?.as_ref()
    }
}

/// Verify a successful full listing, including packages left in config-files
/// state by removal. Missing or malformed output cannot confirm success.
pub fn removal_confirmed(status: &str, id: &str) -> bool {
    !status.is_empty()
        && status.lines().all(|line| {
            let mut fields = line.split('\t');
            let (Some(name), Some(state)) = (fields.next(), fields.next()) else {
                return false;
            };
            !name.is_empty()
                && !state.is_empty()
                && fields.count() == 6
                && (name != id || matches!(state, "config-files" | "not-installed"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "studio:amd64";
    const PATH: &str = "/usr/share/applications/studio.desktop";
    fn status(flags: &str) -> String {
        format!("{ID}\tinstalled\t2.1\t125\t{flags}")
    }
    #[test]
    fn only_unambiguous_optional_installed_packages_are_removable() {
        let owners = format!("{ID}: {PATH}");
        let sizes = status("no\tno\toptional\tinstall");
        let p = Packages::parse(&owners, &sizes);
        let app = p.owner(PATH).unwrap();
        assert_eq!(app.id, ID);
        assert_eq!(app.bytes, Some(128000));
        assert!(app.removable);
        for flags in [
            "yes\tno\toptional\tinstall",
            "no\tyes\toptional\tinstall",
            "no\tno\trequired\tinstall",
            "\t\timportant\tinstall",
            "\t\toptional\thold",
            "no",
        ] {
            let data = status(flags);
            assert!(
                !Packages::parse(&owners, &data)
                    .owner(PATH)
                    .unwrap()
                    .removable
            );
        }
        for other in ["other", "studio:amd64", "studio, other"] {
            let text = format!("{owners}\n{other}: {PATH}");
            assert!(Packages::parse(&text, &sizes).owner(PATH).is_none());
        }
        assert!(Packages::parse(&owners, &format!("{sizes}\n{sizes}"))
            .owner(PATH)
            .is_none());
        assert!(
            Packages::parse(&owners, &sizes.replace("installed", "config-files"))
                .owner(PATH)
                .is_none()
        );
    }
    #[test]
    fn accepts_only_single_concrete_binary_package_names() {
        for id in ["ab", "libfoo++1.0:arm64", "a-b:i386"] {
            assert!(valid_id(id), "{id}");
        }
        for id in [
            "",
            "a",
            "--force-all",
            "/bin/test",
            "A",
            "a b",
            "pkg:*",
            "pkg:any",
            "pkg:native",
            "pkg:",
            "pkg:arm:arm",
            "pkg\n",
            "pkg=2",
            "pkg;foo",
        ] {
            assert!(!valid_id(id), "{id}");
        }
    }
}
