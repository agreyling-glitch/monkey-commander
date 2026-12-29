//! A repeat copy remembers a direction. Each invocation gets a new inventory,
//! a new user selection and a short-lived, content-checked queue operation.
use super::remote::UltimateTarget;
use super::*;
use engine::Status;
use monkey_commander_domain::remote as url;
use monkey_commander_infra::{
    safety,
    xfer::{filenames, repeat as engine},
};
use std::collections::BTreeMap;

mod history;
mod saved;
#[cfg(test)]
mod tests;
mod view;
pub(super) use history::History;
use saved::{End, Pair};

#[derive(Clone)]
struct Resolved {
    path: PathBuf,
    id: Option<String>,
    target: Option<UltimateTarget>,
}
impl Resolved {
    fn current(&self, targets: &[UltimateTarget]) -> bool {
        self.target.as_ref().is_none_or(|t| {
            targets.iter().any(|u| backup::same(t, u))
                && backup::pin(t).is_ok_and(|d| Some(d.id) == self.id)
        })
    }
}

enum Output {
    Compared(engine::Plan),
    Prepared(engine::Copy),
}

#[derive(Default)]
struct Activity {
    count: usize,
    path: String,
    problem: Option<PathBuf>,
}
impl Activity {
    fn update(&mut self, count: usize, path: &str) {
        self.count = count;
        self.path.clear();
        self.path.push_str(path);
    }
}

struct Name {
    issue: engine::Issue,
    value: String,
    existing: bool,
}

fn reserved(plan: &engine::Plan) -> HashSet<String> {
    plan.destination_names()
        .chain(plan.rows.iter().map(|r| r.target.as_str()))
        .map(str::to_uppercase)
        .collect()
}

impl Name {
    /// Inline feedback uses the inventory on screen. The worker still scans
    /// both folders from scratch before accepting any changed mappings.
    fn check(
        &self,
        pair: &Pair,
        taken: &HashSet<String>,
        used: &mut HashSet<String>,
    ) -> Result<(), String> {
        filenames::validate(&self.value)?;
        let key = &self.issue.source;
        if self.existing && pair.names.get(key) == Some(&self.value) {
            return Ok(());
        }
        if !self.issue.folder
            && let Some(ext) = Path::new(key).extension().and_then(|s| s.to_str())
            && ext.is_ascii()
            && !ext.is_empty()
            && !Path::new(&self.value)
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(ext))
        {
            return Err(format!("Keep the .{ext} file extension."));
        }
        let mut dest = String::new();
        for (offset, _) in key.match_indices('/') {
            let parent = &key[..offset];
            dest.push_str(
                pair.names
                    .get(parent)
                    .map(String::as_str)
                    .unwrap_or_else(|| parent.rsplit('/').next().unwrap()),
            );
            dest.push('/');
        }
        dest.push_str(&self.value);
        let folded = dest.to_uppercase();
        if taken.contains(&folded) || !used.insert(folded) {
            return Err(format!("{dest} is already in use. Choose another name."));
        }
        Ok(())
    }
}

pub(super) struct Dialog {
    book: Vec<Pair>,
    saved: Option<Pair>,
    pair: Pair,
    editing: bool,
    remove: bool,
    endpoints: Option<[Resolved; 2]>,
    work: Option<backup::Read<Output>>,
    activity: Arc<Mutex<Activity>>,
    plan: Option<engine::Plan>,
    hashes: bool,
    names: Vec<Name>,
    taken: HashSet<String>,
    remember: bool,
    selected: Vec<bool>,
    ready: Option<engine::Copy>,
    replace: bool,
    error: Option<String>,
}

fn panes(app: &MonkeyCommanderApp) -> Result<Pair, String> {
    if !app.settings.dual {
        return Err(
            "Use F12 to show both panes, then open the source and destination folders.".into(),
        );
    }
    let end = |i: usize| End::capture(&app.sides[i].panel().path, &app.ultimate_sessions);
    let pair = Pair::new(end(app.active)?, end(1 - app.active)?);
    pair.check()?;
    Ok(pair)
}

impl MonkeyCommanderApp {
    pub(super) fn open_repeat(&mut self, id: Option<u64>) {
        match Dialog::open(self, id) {
            Err(e) => self.toast(e, true),
            Ok(panel) => {
                self.queue_open = false;
                self.transfer_review = None;
                self.modal = Modal::Repeat(Box::new(panel));
            }
        }
    }
}

impl Dialog {
    fn open(app: &MonkeyCommanderApp, id: Option<u64>) -> Result<Self, String> {
        let book = saved::load(&saved::location()?)?;
        let (pair, saved) = if let Some(id) = id {
            let (p, reviewed) = app
                .repeats
                .start(id)
                .ok_or("Copy details are no longer available.")?;
            if reviewed {
                let current = book
                    .iter()
                    .find(|c| c.name == p.name && c.from == p.from && c.to == p.to)
                    .ok_or("This saved copy was removed or changed. Reopen Repeat copy.")?;
                (current.clone(), true)
            } else {
                (p.clone(), false)
            }
        } else if let Some(p) = book.first() {
            (p.clone(), true)
        } else {
            let p=panes(app).map_err(|e|format!("Open both folders first, with the source pane active, or save a verified F5 folder copy in Ctrl+J. {e}"))?;
            (p, false)
        };
        let mut d = Self::new(book, pair, saved);
        if saved {
            d.compare(&app.ultimate_sessions, false);
        }
        Ok(d)
    }

    fn new(book: Vec<Pair>, pair: Pair, saved: bool) -> Self {
        Self {
            book,
            saved: saved.then(|| pair.clone()),
            pair,
            editing: !saved,
            remove: false,
            endpoints: None,
            work: None,
            activity: Default::default(),
            plan: None,
            hashes: false,
            names: vec![],
            taken: HashSet::new(),
            remember: true,
            selected: vec![],
            ready: None,
            replace: false,
            error: None,
        }
    }

    fn clear(&mut self) {
        self.work = None;
        self.activity = Default::default();
        self.plan = None;
        self.selected.clear();
        self.names.clear();
        self.taken.clear();
        self.ready = None;
        self.replace = false;
        self.error = None;
        self.endpoints = None;
    }

    fn choose(&mut self, pair: Pair, targets: &[UltimateTarget]) {
        *self = Self::new(std::mem::take(&mut self.book), pair, true);
        self.compare(targets, false);
    }

    fn persist(&mut self, next: Option<Pair>) -> Result<(), String> {
        if self.saved != next {
            self.book = saved::save(&saved::location()?, self.saved.as_ref(), next.as_ref())?;
            self.saved = next;
        }
        Ok(())
    }

    fn compare(&mut self, targets: &[UltimateTarget], hashes: bool) {
        self.clear();
        self.editing = false;
        self.hashes = hashes;
        let resolve = || -> Result<_, String> {
            self.pair.check()?;
            Ok((
                self.pair.from.resolve(targets)?,
                self.pair.to.resolve(targets)?,
            ))
        };
        let (a, b) = match resolve() {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.endpoints = Some([a.clone(), b.clone()]);
        let options = self.pair.options();
        let activity = self.activity.clone();
        self.work = Some(backup::Read::start(move |cancel| {
            let mut problem = None;
            let result = engine::compare_with_location(
                a.path,
                a.id,
                b.path,
                b.id,
                options,
                hashes,
                cancel,
                &mut |count, path| activity.lock().unwrap().update(count, path),
                &mut problem,
            );
            activity.lock().unwrap().problem = problem;
            result.map(Output::Compared)
        }));
    }

    fn accept(&mut self, plan: engine::Plan) -> Result<(), String> {
        if !plan.issues.is_empty() {
            self.taken = reserved(&plan);
            self.names = plan
                .issues
                .iter()
                .map(|issue| Name {
                    value: issue.suggested.clone(),
                    issue: issue.clone(),
                    existing: false,
                })
                .collect();
            return Ok(());
        }
        if self.remember
            && !self.pair.names.is_empty()
            && let Some(mut saved) = self.saved.clone()
        {
            self.pair.record(plan.hashes());
            saved.names = self.pair.names.clone();
            saved.approved = self.pair.approved.clone();
            self.persist(Some(saved))?;
        }
        self.selected = new_only(&plan.rows);
        self.plan = Some(plan);
        Ok(())
    }

    fn poll(&mut self, ctx: &egui::Context, targets: &[UltimateTarget]) {
        if self
            .endpoints
            .as_ref()
            .is_some_and(|ends| !ends.iter().all(|e| e.current(targets)))
        {
            self.clear();
            self.error=Some("The connection or device ID changed. Reconnect the original Ultimate and compare again.".into());
            return;
        }
        let Some(work) = self.work.as_mut() else {
            return;
        };
        work.poll(ctx);
        let Some(out) = work.result.take() else {
            return;
        };
        self.work = None;
        match out {
            Ok(Output::Compared(plan)) => {
                if let Err(e) = self.accept(plan) {
                    self.error = Some(e);
                }
            }
            Ok(Output::Prepared(copy)) => self.ready = Some(copy),
            Err(e) => {
                self.plan = None;
                self.selected.clear();
                self.error = Some(e);
            }
        }
    }

    fn selected_indices(&self) -> Vec<usize> {
        self.selected
            .iter()
            .enumerate()
            .filter_map(|(i, &yes)| yes.then_some(i))
            .collect()
    }

    fn prepare(&mut self) {
        let Some(plan) = self.plan.clone() else {
            return;
        };
        let selected = self.selected_indices();
        self.ready = None;
        self.replace = false;
        self.activity = Default::default();
        let activity = self.activity.clone();
        self.work = Some(backup::Read::start(move |cancel| {
            let mut problem = None;
            let result = plan.prepare_with_location(
                &selected,
                cancel,
                &mut |count, path| activity.lock().unwrap().update(count, path),
                &mut problem,
            );
            activity.lock().unwrap().problem = problem;
            result.map(Output::Prepared)
        }));
    }

    fn permission(&self) -> Result<(), String> {
        let [_, b] = self
            .endpoints
            .as_ref()
            .ok_or("Compare again before copying.")?;
        safety::check_file(&b.path, false)?;
        // Only inspect per-file exceptions for the current mode in the UI.
        // The worker checks every path again before preparing and publishing.
        let mode = safety::mode();
        if let Some(plan) = &self.plan {
            for (&on, row) in self.selected.iter().zip(&plan.rows) {
                if on {
                    if (mode == safety::Mode::Originals && row.status == Status::Different)
                        || (mode == safety::Mode::Images
                            && safety::is_image(Path::new(&row.target)))
                    {
                        let dest = b.path.join(&row.target);
                        let dest = url::normalize(&dest).unwrap_or(dest);
                        safety::check_file(&dest, row.status == Status::Different)?;
                    }
                    if row.bytes == 0 && b.id.is_some() {
                        return Err(format!(
                            "{} is empty (0 bytes). Deselect it before copying to an Ultimate.",
                            row.source
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn enqueue(&mut self, app: &mut MonkeyCommanderApp) -> Result<(), String> {
        self.permission()?;
        let [a, b] = self.endpoints.as_ref().unwrap();
        if !a.current(&app.ultimate_sessions) || !b.current(&app.ultimate_sessions) {
            return Err("Device ID changed. Reconnect and compare again.".into());
        }
        let plan = self.plan.as_ref().ok_or("Compare again.")?;
        if !self.replace
            && self
                .selected
                .iter()
                .zip(&plan.rows)
                .any(|(&on, r)| on && r.status == Status::Different)
        {
            return Err("Confirm the selected replacements.".into());
        }
        let saved = self.saved.clone().ok_or("Save this folder pair first.")?;
        let copy = self.ready.take().ok_or("Review the selection again.")?;
        let spec = OpSpec::Copy {
            sources: vec![a.path.clone()],
            dest: b.path.clone(),
            overwrite: false,
        };
        let title = format!(
            "Repeat copy · {} · {} → {}",
            saved.name,
            saved.from.label(),
            saved.to.label()
        );
        let next = copy.clone();
        let id = app
            .queue
            .push_reviewed_copy(spec, title, move |rep| next.run(rep));
        app.repeats.add(id, saved, &self.pair, &copy);
        app.queue_open = true;
        app.ctx.request_repaint();
        Ok(())
    }
}

fn new_only(rows: &[engine::Row]) -> Vec<bool> {
    rows.iter().map(|r| r.status == Status::New).collect()
}
