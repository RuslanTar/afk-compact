//! push_words: the branches a shell line's ordinary pushes go to (plugin/helper/lib/git.pm
//! `plain_pushes`), for the watcher. The words and the reading of one push are git_words'.

use super::git_words::{plain_push, words};
use crate::jsonc::PStr;
use crate::skills::perl::{S, take_failure};

/// `s{(?<=.)/+\z}{}`.
fn no_end_slash(p: &[u8]) -> &[u8] {
    let n = p.iter().rev().take_while(|c| **c == b'/').count();
    // one character stays; a newline is no `.`
    let from = p.len() - n;
    match from {
        0 if n > 0 => &p[..1],
        _ if n > 0 && p[from - 1] == b'\n' => &p[..from + 1],
        _ => &p[..from],
    }
}

/// git::plain_pushes: `remote/branch` for every push of the line when each is an ordinary one that names
/// its branch; None when the line could push somewhere else than it says. `cwd`: where it runs.
pub fn plain_pushes(cmd: &[u8], cwd: Option<&[u8]>) -> Option<Vec<Vec<u8>>> {
    let out = read(cmd, cwd);
    // a pattern without an answer: no push is known to be ordinary
    if take_failure().is_some() { None } else { out }
}

fn read(cmd: &[u8], cwd: Option<&[u8]>) -> Option<Vec<Vec<u8>>> {
    let (mut to, mut pushes, mut said) = (Vec::new(), 0, 0);
    for w in words(&S(PStr::bytes(cmd)), true) {
        for x in &w {
            let x = x.0.b.to_ascii_lowercase();
            said += x.windows(4).filter(|p| p == b"push").count();
        }
        const RUNNER: &str = r"\A(?:rtk|proxy|command|builtin|time|nice|timeout|[({]|-[nk]|[0-9]+[smh]?)\z";
        let skip = w.iter().take_while(|x| x.m(RUNNER, "")).count();
        let c = &w[skip..];
        let Some(first) = c.first() else { continue };
        let setup = |x: &S| x.m(r"\A(?:export |\W*)?GIT_\w+=|\.git\/|\.gitconfig", "");
        if c.iter().any(setup) || first.m(r"\A[({]?(?:pushd|popd|chdir|eval|source|\.|\$.*)\z", "") {
            return None;
        }
        if first.m(r"\A[({]?cd\z", "") {
            let stays = c.len() == 2
                && cwd.is_some_and(|d| {
                    !d.is_empty() && no_end_slash(&c[1].0.b) == no_end_slash(d)
                });
            if !stays {
                return None;
            }
        }
        if *first == "git" && c.len() > 1 && c[1].m(r"\A(?:remote|config)\z", "") {
            return None;
        }
        let Some(p) = plain_push(c).filter(|p| !p.to.is_empty()) else {
            continue;
        };
        pushes += 1;
        let remote = p.remote.map_or_else(|| b"origin".to_vec(), |r| r.0.b);
        to.extend(p.to.iter().map(|t| [&remote[..], b"/", &t.0.b].concat()));
    }
    (pushes > 0 && pushes == said).then_some(to)
}
