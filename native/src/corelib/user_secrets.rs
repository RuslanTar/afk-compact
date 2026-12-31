//! The user's HARD and WARN rules over a text (plugin/helper/lib/secrets.pm `_user_spans`, and what
//! `scan` and `redact` make of it). They run through userre, under its time bound.
//!
//! **A rule that gave no answer withholds.** One that was stopped, was not reached after a stopped
//! HARD rule, or that this helper cannot match counts as a hit of its class over the whole text
//! (`regex-timeout`): with a HARD one among them no text is ever called clean. Only a stopped
//! HARD rule ends the run, so a HARD rule after a stopped WARN one still runs. A pattern this helper
//! does not support sends the whole call to Perl before it starts (rc.rs `NeedsPerl`); here it is
//! the backstop.

use super::rc::RunCtx;
use super::settings_rules::{Extra, ExtraClass, ExtraRule};
use super::userre::{Call, Entry, Pattern, Session, UserRe, Values};
use crate::jsonc::PStr;
use crate::rx::{Hay, Rx, RxErr};
use crate::secrets::{self, Hit, Spans, UserHits, UserSpans};
use std::sync::Arc;
use std::time::Instant;

/// secrets.pm's job: how many matches, then the ends of their spans, those that touch as one.
/// No match is empty: a rule that can match nothing is Perl's (rx/listed.rs). One that were is no
/// answer, so the rule would count as stopped: withheld.
fn spans_job(rx: &Rx, hay: &Hay, by: Instant) -> Result<Values, RxErr> {
    let mut n = 0;
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for g in rx.all_by(hay, Some(by))? {
        let Some((s, e)) = g[0].filter(|(s, e)| s < e) else {
            return Err(RxErr::Limit("an empty match".into()));
        };
        n += 1;
        match spans.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => spans.push((s, e)),
        }
    }
    let ends = spans.iter().flat_map(|&(s, e)| [Some(s), Some(e)]);
    Ok(std::iter::once(Some(n)).chain(ends).collect())
}

/// secrets::_user_spans. `classes`: the classes asked for, all for None or an empty list. The
/// spans are bytes of the text's buffer (Perl: characters).
pub fn user_spans(
    user: &mut UserRe,
    ses: &mut dyn Session,
    x: &Extra,
    classes: Option<&[&str]>,
    text: &Arc<PStr>,
) -> UserSpans {
    let want = |c: ExtraClass| classes.is_none_or(|l| l.is_empty() || l.contains(&c.name()));
    let rules: Vec<&ExtraRule> = x.rules.iter().filter(|r| want(r.class)).collect();
    let entries: Vec<Entry> = rules
        .iter()
        .map(|r| Entry {
            re: Pattern::Re(Arc::clone(&r.rx)),
            at: r.at,
        })
        .collect();
    let answer = user.run(
        ses,
        &Call {
            key: "secret_extra_rules",
            entries: &entries,
            job: spans_job,
            tag: "spans",
            text,
            halt: &|i: usize| rules[i].class == ExtraClass::Hard,
        },
    );
    // an entry that cannot match this text: nothing ran
    let got = |i: usize| answer.as_ref().ok().and_then(|a| a.values[i].as_ref());
    let place = answer.as_ref().ok().map(|a| a.places(text));
    let mut out = UserSpans::default();
    let mut none: Vec<ExtraClass> = x.unsupported.iter().map(|(_, c)| *c).collect();
    none.retain(|c| want(*c));
    for (i, r) in rules.iter().enumerate() {
        let Some(v) = got(i) else {
            none.push(r.class);
            continue;
        };
        let count = v.first().copied().flatten();
        let at = |k: usize| {
            let place = place.as_ref()?;
            Some(place(v.get(k).copied()??))
        };
        out.rules.push(UserHits {
            id: r.id(),
            class: r.class.name(),
            count: count.unwrap_or(0),
            spans: (1..v.len())
                .step_by(2)
                .filter_map(|k| Some((at(k)?, at(k + 1)?)))
                .collect(),
        });
    }
    out.stopped = match (none.contains(&ExtraClass::Hard), none.is_empty()) {
        (true, _) => Some(ExtraClass::Hard.name()),
        (false, false) => Some(ExtraClass::Warn.name()),
        (false, true) => None,
    };
    out
}

/// A hit and the numbers of the lines its matches start on.
pub type HitLines = (Hit, Option<Vec<usize>>);

impl RunCtx {
    /// The shipped rules, compiled once.
    pub(super) fn shipped(&mut self) -> Result<Arc<secrets::Rules>, String> {
        if let Some(r) = &self.rules {
            return Ok(Arc::clone(r));
        }
        let r = Arc::new(self.spec.as_ref().map_err(Clone::clone)?.secret_rules()?);
        self.rules = Some(Arc::clone(&r));
        Ok(r)
    }

    /// The deadline is looked at once before the user's patterns run: they have a time bound of their
    /// own, and one that is stopped there is not over this one.
    fn user_spans(&mut self, classes: Option<&[&str]>, text: &PStr) -> Result<UserSpans, String> {
        let x = Arc::clone(&self.extra);
        let want =
            |r: &ExtraRule| classes.is_none_or(|l| l.is_empty() || l.contains(&r.class.name()));
        if x.rules.iter().any(want) {
            secrets::check_deadline(self.scan_deadline)?;
        }
        let text = Arc::new(text.clone());
        Ok(self.with_re(|user, ses| user_spans(user, ses, &x, classes, &text)))
    }

    /// secrets::scan: the shipped rules, then the user's. An error (a spec that cannot be read, or
    /// [`secrets::OVER_BUDGET`] past `scan_deadline`) is no clean text: end the command with it.
    pub fn scan(&mut self, text: &PStr) -> Result<Vec<Hit>, String> {
        let found = self.scan_spans(text)?;
        Ok(found.into_iter().map(|(h, _)| h).collect())
    }

    /// secrets::scan with `lines`: each hit and the numbers of the lines its matches start on; None for
    /// a stopped rule's.
    pub fn scan_lines(&mut self, text: &PStr) -> Result<Vec<HitLines>, String> {
        let lines = |s: Spans| (!s.is_empty()).then(|| secrets::line_numbers(text, &s));
        let found = self.scan_spans(text)?;
        Ok(found.into_iter().map(|(h, s)| (h, lines(s))).collect())
    }

    fn scan_spans(&mut self, text: &PStr) -> Result<Vec<(Hit, Spans)>, String> {
        if text.b.is_empty() {
            return Ok(Vec::new());
        }
        let rules = self.shipped()?;
        let user = self.user_spans(None, text)?;
        Ok(secrets::scan_by(&rules, text, &user, self.scan_deadline)?)
    }

    /// secrets::redact: the text with each hit of these classes (None: all) replaced, and the hits.
    pub fn redact(
        &mut self,
        text: &PStr,
        classes: Option<&[&str]>,
    ) -> Result<(PStr, Vec<Hit>), String> {
        let rules = self.shipped()?;
        let user = self.user_spans(classes, text)?;
        let by = self.scan_deadline;
        Ok(secrets::redact_by(&rules, text, classes, &user, by)?)
    }
}
