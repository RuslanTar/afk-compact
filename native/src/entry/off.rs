//! HOOK-9: the rulings pages' hooks end before any helper starts while the pages are off.

use super::paths;
use super::words::Env;

const OPTION: &str = "CLAUDE_PLUGIN_OPTION_RULINGS_PAGES";

/// Whether this call ends here: `hook UserPromptSubmit`, or `hook SessionStart --page N`, with the
/// pages off by the option, or at the option's default with a settings file that does not name them.
pub fn ends(args: &[String], env: &Env) -> bool {
    let at = |i: usize| args.get(i).map_or("", String::as_str);
    let page = match at(1) {
        "UserPromptSubmit" => true,
        "SessionStart" => at(2) == "--page",
        _ => false,
    };
    if at(0) != "hook" || !page {
        return false;
    }
    let v = env.text(OPTION);
    if v.is_empty() {
        return unnamed(env);
    }
    ["0", "false", "no", "off"]
        .iter()
        .any(|w| v.eq_ignore_ascii_case(w))
}

/// The user's settings file is missing, or a plain file that holds neither the setting's name nor a
/// `\u` escape, which could spell it. Anything that cannot be told is the helper's to answer.
fn unnamed(env: &Env) -> bool {
    let dir = match env.text("CLAUDE_CONFIG_DIR") {
        "" => paths::home(env).map(|h| h + "/.claude"),
        d => paths::whole(d),
    };
    let Some(dir) = dir else { return false };
    let file = format!("{}/settings.json", dir.trim_end_matches('/'));
    match std::fs::symlink_metadata(&file) {
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        Ok(_) => {
            std::fs::metadata(&file).is_ok_and(|m| m.is_file())
                && std::fs::read(&file).is_ok_and(|b| !names_pages(&b))
        }
    }
}

fn names_pages(b: &[u8]) -> bool {
    let has = |w: &[u8]| b.windows(w.len()).any(|x| x == w);
    has(b"rulings_pages") || has(br"\u")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pages_hooks_and_only_when_off() {
        let ends = |a: &[&str], v: &str| {
            let a: Vec<String> = a.iter().map(|x| x.to_string()).collect();
            super::ends(&a, &Env::of([(OPTION.to_string(), v.to_string())]))
        };
        for v in ["0", "False", "NO", "off"] {
            assert!(ends(&["hook", "UserPromptSubmit", "x"], v), "{v}");
            assert!(ends(&["hook", "SessionStart", "--page", "1"], v), "{v}");
            assert!(!ends(&["hook", "SessionStart"], v));
            assert!(!ends(&["hook", "Stop"], v));
            assert!(!ends(&["log", "UserPromptSubmit"], v));
        }
        // (at the default with no home folder nothing can be told)
        for v in ["true", "1", " 0", "${user_config.rulings_pages}", ""] {
            assert!(!ends(&["hook", "UserPromptSubmit"], v), "{v}");
        }
        assert!(names_pages(br#"{"rulings_pages":1}"#) && names_pages(br#"{"\u0072":1}"#));
        assert!(!names_pages(b"{}") && !names_pages(b""));
    }
}
