//! Display-only shortening of Windows startup commands. The full row remains
//! the source for search, details and actions.
use agg_gui::{elide_text, EllipsisMode};

pub(super) fn label(text: &str, width: f64, measure: impl Fn(&str) -> f64) -> String {
    if measure(text) <= width {
        return text.into();
    }
    let Some((program, args, quote)) = parts(text.trim()) else {
        return elide_text(text, width, EllipsisMode::End, measure);
    };
    let name = program.rsplit('\\').next().unwrap_or_default();
    // A full program path takes priority over the arguments. When space
    // runs out, shorten the directory before shortening the file name.
    let marker = if args.is_empty() { "" } else { " …" };
    let available = width - measure(&format!("{quote}{quote}{marker}"));
    if available < measure("…") {
        return elide_text(text, width, EllipsisMode::End, measure);
    }
    let mut path = elide_text(program, available, EllipsisMode::PathMiddle, &measure);
    if !path.ends_with(name) {
        path = super::compact(&format!("…\\{name}"), available, &measure);
    }
    let shown = format!("{quote}{path}{quote}");
    if args.is_empty() {
        return shown;
    }
    let rest = width - measure(&shown);
    if measure(args) <= rest {
        return format!("{shown}{args}");
    }
    let clipped = elide_text(args, rest, EllipsisMode::End, &measure);
    if clipped.trim().trim_end_matches(['.', '…']).is_empty() {
        format!("{shown}{marker}")
    } else {
        format!("{shown}{clipped}")
    }
}

// Only shorten a complete absolute path in the first token. This does
// not resolve a command line or infer the target of an argument.
fn parts(text: &str) -> Option<(&str, &str, &str)> {
    let (program, args, quote) = if let Some(rest) = text.strip_prefix('"') {
        let (program, args) = rest.split_once('"')?;
        if !args.is_empty() && !args.starts_with(char::is_whitespace) {
            return None;
        }
        (program, args, "\"")
    } else {
        let end = text.find(char::is_whitespace).unwrap_or(text.len());
        (&text[..end], &text[end..], "")
    };
    let (_, name) = program.rsplit_once('\\')?;
    super::file_kind(name)?;
    super::direct_path(name, program)?;
    Some((program, args, quote))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(s: &str) -> f64 {
        s.chars().count() as f64
    }

    #[test]
    fn keep_the_program_visible_before_long_arguments() {
        for text in [
            r#""C:\Programs\Desk.exe" --background"#,
            r"C:\Programs\Desk.exe --open C:\Inbox\Mail.exe",
            r#""\\Host\Team Apps\Desk.exe" /quiet"#,
        ] {
            let short = label(text, 14., width);
            assert!(short.contains("Desk.exe"), "{short}");
            assert!(short.ends_with(" …"), "{short}");
            assert!(width(&short) <= 14.);
            assert_eq!(label(text, 100., width), text);
        }
    }

    #[test]
    fn long_names_keep_their_extension_and_commands_keep_their_quotes() {
        let text = r#""C:\Editors\Very Long Document Editor.exe" --open C:\Demo.txt"#;
        for budget in 14..=64 {
            let shown = label(text, budget as f64, width);
            assert!(width(&shown) <= budget as f64, "{budget} {shown}");
            assert!(
                shown.starts_with('"') && shown.contains(".exe\""),
                "{shown}"
            );
        }
    }

    #[test]
    fn never_promote_an_argument_or_guess_at_a_broken_quote() {
        for text in [
            r#"helper "C:\Program Files\Desk.exe""#,
            r#""C:\Programs\Desk.exe --background"#,
            r"C:\Program Files\Desk.exe --background",
            r#""C:\Programs\Desk.exe"suffix"#,
        ] {
            assert_eq!(
                label(text, 14., width),
                elide_text(text, 14., EllipsisMode::End, width)
            );
        }
    }
}
