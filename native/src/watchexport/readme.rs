//! watchexport/readme: README.txt of a bundle (plugin/helper/lib/watch/export.pm `_readme`): what the zip
//! holds, in the reader's words. With summaries or handoffs it says so, and that business content in them
//! is not masked.

/// The kinds of session text the user added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct With {
    pub summaries: bool,
    pub handoffs: bool,
}

impl With {
    pub const ALL: [With; 4] = [
        With::of(false, false),
        With::of(true, false),
        With::of(false, true),
        With::of(true, true),
    ];

    const fn of(summaries: bool, handoffs: bool) -> With {
        With {
            summaries,
            handoffs,
        }
    }

    pub fn has(self, kind: &str) -> bool {
        match kind {
            "summaries" => self.summaries,
            "handoffs" => self.handoffs,
            _ => false,
        }
    }

    pub fn any(self) -> bool {
        self.summaries || self.handoffs
    }
}

/// What is never inside.
fn never(with: With) -> Vec<String> {
    if !with.any() {
        return [
            "Never inside: conversation text, summaries, handoffs, commands, file or folder paths, repo,",
            "branch or bucket names, settings paths, secrets. Session, agent and task ids are replaced by",
            "keyed hashes that only your machine can make.",
        ]
        .map(String::from)
        .to_vec();
    }
    let kinds = [(with.summaries, "summaries"), (with.handoffs, "handoffs")];
    let added = kinds.iter().filter(|(on, _)| *on).map(|(_, k)| *k);
    let mut out: Vec<String> = added
        .clone()
        .map(|k| {
            let what = if k == "summaries" {
                "compaction summaries"
            } else {
                k
            };
            format!("{k}/ holds {what} you chose to add when you made this file.")
        })
        .collect();
    let dirs: Vec<String> = added.map(|k| format!("{k}/")).collect();
    let left = kinds.iter().filter(|(on, _)| !on);
    let left: String = left.map(|(_, k)| format!("{k}, ")).collect();
    out.extend([
        "They hold your sessions' text. Secrets and your names, paths and hosts were scanned and any".into(),
        "file with a hit was left out, but business content is not masked.".into(),
        String::new(),
        format!(
            "Outside {}, never inside: conversation text, {left}commands, file or folder paths,",
            dirs.join(" and ")
        ),
        "repo, branch or bucket names, settings paths, secrets. Session, agent and task ids are replaced"
            .into(),
        "by keyed hashes that only your machine can make.".into(),
    ]);
    out
}

pub fn readme(brand: &str, with: With) -> String {
    format!(
        "{brand} report

This zip holds the content-free logs of the {brand} plugin, so that its developer can
see how the plugin behaved on your machine. You made this file yourself; the plugin sent nothing.

Inside: manifest.json (versions, operating system, file list with sha256 values), config.json
(your settings as classes: numbers, on/off, default or changed, counts of list items),
probes.json (capability checks already recorded), sizes.json (log sizes per file kind),
keep-warm.json (keep-warm counts per idle gap: pings, results, stop reasons, the cache result
of the next request) and rows/ (one file per session: event rows with ids, counts, enum values
and times).

{}

Times are included as they were logged (date, time and time zone offset), so rows can be
lined up with release dates.

To look inside: unzip -l <file>, or open the files in any text editor.
",
        never(with).join("\n")
    )
}
