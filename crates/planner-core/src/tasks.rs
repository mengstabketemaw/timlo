//! Tasks: pieces of work that move through stages, each with a journey of
//! steps ("Coding" → "Waiting for deployment" → "Testing" → "Bug found" …).
//!
//! A task's stage is never stored; it follows from its steps:
//! - **done**: the task is finished (`done = 1`);
//! - **waiting**: its current (open) step is a `waiting` step;
//! - **active**: its current step is any other kind;
//! - **backlog**: it has no open step (never started, or paused).
//!
//! Every task belongs to a space, work or private, and the app shows one
//! space at a time. Only one task per space may be active at a time:
//! starting one while another in its space is active needs the other one
//! parked (back to the backlog, or waiting).
//!
//! Any open step may carry a reminder time (`remind_at`), e.g. "follow up on
//! the deployment on Thursday". Each device fires reminders from its own copy.
//! Both tables are synced like every other.

use std::fmt::Write as _;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::store::{new_id, stamp, Store};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Backlog,
    Active,
    Waiting,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    /// Doing it yourself: coding, writing, fixing.
    Work,
    /// Waiting on someone or something else.
    Waiting,
    /// Checking it works.
    Testing,
    /// Something went wrong: a bug, a rejection.
    Issue,
}

impl StepKind {
    pub fn as_str(self) -> &'static str {
        match self {
            StepKind::Work => "work",
            StepKind::Waiting => "waiting",
            StepKind::Testing => "testing",
            StepKind::Issue => "issue",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "work" => StepKind::Work,
            "waiting" => StepKind::Waiting,
            "testing" => StepKind::Testing,
            "issue" => StepKind::Issue,
            _ => return None,
        })
    }

    /// The stage a task is in while a step of this kind is open.
    pub fn stage(self) -> Stage {
        if self == StepKind::Waiting {
            Stage::Waiting
        } else {
            Stage::Active
        }
    }
}

/// Which side of life a task belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Space {
    #[default]
    Work,
    Private,
}

impl Space {
    pub fn as_str(self) -> &'static str {
        match self {
            Space::Work => "work",
            Space::Private => "private",
        }
    }

    /// Anything unknown (a space from a newer version) reads as work.
    pub fn parse(s: &str) -> Self {
        if s == "private" {
            Space::Private
        } else {
            Space::Work
        }
    }

    fn label(self) -> &'static str {
        match self {
            Space::Work => "Work",
            Space::Private => "Private",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    pub id: String,
    pub task_id: String,
    pub kind: StepKind,
    pub title: String,
    pub note: Option<String>,
    /// Unix ms.
    pub started_at: i64,
    /// Unix ms; `None` while it is the task's current step.
    pub ended_at: Option<i64>,
    /// Unix ms: remind me about this step then (only while it is open).
    pub remind_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub notes: Option<String>,
    pub space: Space,
    pub stage: Stage,
    /// Unix ms.
    pub done_at: Option<i64>,
    pub created_at: i64,
    /// Unix ms of the last change to the task or its steps.
    pub updated_at: i64,
    /// The journey, oldest first.
    pub steps: Vec<Step>,
}

impl Task {
    /// The open step, if the task is under way.
    pub fn current(&self) -> Option<&Step> {
        self.steps.iter().rev().find(|s| s.ended_at.is_none())
    }
}

/// A new step as written by a caller.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct StepInput {
    pub kind: StepKind,
    pub title: String,
    pub note: Option<String>,
    pub remind_at: Option<i64>,
}

/// What to do with the active task when another one becomes active.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "to", rename_all = "lowercase")]
pub enum Park {
    /// Pause it: end its current step, back to the backlog.
    Backlog,
    /// It now waits on something: start a waiting step.
    Waiting { title: String, remind_at: Option<i64> },
}

/// A reminder due now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskReminder {
    pub task_id: String,
    pub step_id: String,
    pub title: String,
    pub body: String,
}

const TASK_COLS: &str = "id, title, notes, done, done_at, created_at, updated_at, space";
const STEP_COLS: &str = "id, task_id, kind, title, note, started_at, ended_at, remind_at";

struct TaskRow {
    id: String,
    title: String,
    notes: Option<String>,
    done: bool,
    done_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
    space: Space,
}

fn task_row(r: &Row) -> rusqlite::Result<TaskRow> {
    Ok(TaskRow {
        id: r.get(0)?,
        title: r.get(1)?,
        notes: r.get(2)?,
        done: r.get::<_, i64>(3)? != 0,
        done_at: r.get(4)?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        space: Space::parse(&r.get::<_, String>(7)?),
    })
}

fn step_row(r: &Row) -> rusqlite::Result<Step> {
    let kind: String = r.get(2)?;
    Ok(Step {
        id: r.get(0)?,
        task_id: r.get(1)?,
        // A kind from a newer version reads as plain work.
        kind: StepKind::parse(&kind).unwrap_or(StepKind::Work),
        title: r.get(3)?,
        note: r.get(4)?,
        started_at: r.get(5)?,
        ended_at: r.get(6)?,
        remind_at: r.get(7)?,
    })
}

fn build(t: TaskRow, steps: Vec<Step>) -> Task {
    let open = steps.iter().rev().find(|s| s.ended_at.is_none());
    let stage = if t.done {
        Stage::Done
    } else {
        open.map_or(Stage::Backlog, |s| s.kind.stage())
    };
    let updated_at = steps.iter().fold(t.updated_at, |m, s| m.max(s.ended_at.unwrap_or(s.started_at)));
    Task {
        id: t.id,
        title: t.title,
        notes: t.notes,
        space: t.space,
        stage,
        done_at: t.done_at,
        created_at: t.created_at,
        updated_at,
        steps,
    }
}

fn clean_title(title: &str, what: &str) -> Result<String> {
    let t = title.trim();
    if t.is_empty() {
        bail!("a {what} needs a title");
    }
    Ok(t.to_string())
}

fn clean_note(note: Option<&str>) -> Option<String> {
    note.map(str::trim_end).filter(|n| !n.trim().is_empty()).map(str::to_string)
}

fn stage_rank(s: Stage) -> u8 {
    match s {
        Stage::Active => 0,
        Stage::Waiting => 1,
        Stage::Backlog => 2,
        Stage::Done => 3,
    }
}

impl Store {
    /// Databases from before spaces: every task so far is a work task.
    pub(crate) fn add_task_space(&self) -> Result<()> {
        let has: bool = self.conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('tasks') WHERE name = 'space'",
            [],
            |r| r.get::<_, i64>(0).map(|n| n > 0),
        )?;
        if !has {
            self.conn.execute_batch("ALTER TABLE tasks ADD COLUMN space TEXT NOT NULL DEFAULT 'work'")?;
        }
        Ok(())
    }

    /// Subtasks were dropped when steps came in; clear any left over (also
    /// ones that sync in later from a device still on the old version).
    pub(crate) fn drop_subtasks(&self) -> Result<()> {
        self.conn.execute(
            "UPDATE tasks SET deleted = 1, updated_at = ?1 WHERE parent_id IS NOT NULL AND deleted = 0",
            [stamp()],
        )?;
        Ok(())
    }

    fn steps_of(&self, task_id: &str) -> Result<Vec<Step>> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT {STEP_COLS} FROM task_steps WHERE task_id = ?1 AND deleted = 0 ORDER BY started_at, rowid"
        ))?;
        let v = st.query_map([task_id], step_row)?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Tasks in `space` with their steps: active, then waiting (longest
    /// waiting first), then the backlog (newest first), then (if
    /// `include_done`) done ones, most recently finished first.
    pub fn tasks(&self, space: Space, include_done: bool) -> Result<Vec<Task>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {TASK_COLS} FROM tasks
             WHERE deleted = 0 AND parent_id IS NULL AND space = ?1 AND (?2 OR done = 0)"
        ))?;
        let rows: Vec<TaskRow> =
            st.query_map(params![space.as_str(), include_done], task_row)?.collect::<rusqlite::Result<_>>()?;
        let mut tasks = Vec::with_capacity(rows.len());
        for t in rows {
            let steps = self.steps_of(&t.id)?;
            tasks.push(build(t, steps));
        }
        tasks.sort_by_key(|t| {
            let key = match t.stage {
                Stage::Waiting => t.current().map_or(0, |s| s.started_at),
                Stage::Done => -t.done_at.unwrap_or(0),
                _ => -t.created_at,
            };
            (stage_rank(t.stage), key)
        });
        Ok(tasks)
    }

    /// How many tasks in `space` are done (and so hidden by default).
    pub fn done_task_count(&self, space: Space) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM tasks WHERE deleted = 0 AND parent_id IS NULL AND done = 1 AND space = ?1",
            [space.as_str()],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    pub fn task(&self, id: &str) -> Result<Option<Task>> {
        let row = self
            .conn
            .query_row(
                &format!("SELECT {TASK_COLS} FROM tasks WHERE id = ?1 AND deleted = 0 AND parent_id IS NULL"),
                [id],
                task_row,
            )
            .optional()?;
        match row {
            Some(t) => {
                let steps = self.steps_of(&t.id)?;
                Ok(Some(build(t, steps)))
            }
            None => Ok(None),
        }
    }

    fn must_task(&self, id: &str) -> Result<Task> {
        self.task(id)?.context("that task no longer exists")
    }

    /// The task under way right now in `space`, if any.
    pub fn active_task(&self, space: Space) -> Result<Option<Task>> {
        let mut st = self.conn.prepare(
            "SELECT DISTINCT t.id FROM tasks t JOIN task_steps s ON s.task_id = t.id
             WHERE t.deleted = 0 AND t.done = 0 AND t.parent_id IS NULL AND t.space = ?1
               AND s.deleted = 0 AND s.ended_at IS NULL",
        )?;
        let ids: Vec<String> = st.query_map([space.as_str()], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for id in ids {
            if let Some(t) = self.task(&id)? {
                if t.stage == Stage::Active {
                    return Ok(Some(t));
                }
            }
        }
        Ok(None)
    }

    /// A new task in `space`, in the backlog.
    pub fn add_task(&self, title: &str, space: Space) -> Result<Task> {
        let title = clean_title(title, "task")?;
        let now = stamp();
        let id = new_id();
        self.conn.execute(
            "INSERT INTO tasks (id, parent_id, title, notes, done, done_at, created_at, updated_at, deleted, space)
             VALUES (?1, NULL, ?2, NULL, 0, NULL, ?3, ?3, 0, ?4)",
            params![id, title, now, space.as_str()],
        )?;
        self.must_task(&id)
    }

    /// Change the title and notes (empty notes are cleared).
    pub fn update_task(&self, id: &str, title: &str, notes: Option<&str>) -> Result<()> {
        let title = clean_title(title, "task")?;
        let notes = clean_note(notes);
        let n = self.conn.execute(
            "UPDATE tasks SET title = ?2, notes = ?3, updated_at = ?4
             WHERE id = ?1 AND deleted = 0 AND (title IS NOT ?2 OR notes IS NOT ?3)",
            params![id, title, notes, stamp()],
        )?;
        if n == 0 && self.task(id)?.is_none() {
            bail!("that task no longer exists");
        }
        Ok(())
    }

    /// Move the task to the other space. An active task can't join a space
    /// that already has one.
    pub fn set_task_space(&self, id: &str, space: Space) -> Result<()> {
        self.with_tx(|s| {
            let task = s.must_task(id)?;
            if task.space == space {
                return Ok(());
            }
            if task.stage == Stage::Active {
                if let Some(other) = s.active_task(space)? {
                    bail!(
                        "“{}” is already in progress in {}; move this one to the backlog or to waiting first",
                        other.title,
                        space.label()
                    );
                }
            }
            s.conn.execute(
                "UPDATE tasks SET space = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, space.as_str(), stamp()],
            )?;
            Ok(())
        })
    }

    /// End the task's open step(s) at `now`.
    fn close_steps(&self, task_id: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE task_steps SET ended_at = ?2, updated_at = ?2
             WHERE task_id = ?1 AND deleted = 0 AND ended_at IS NULL",
            params![task_id, now],
        )?;
        Ok(())
    }

    fn insert_step(&self, task_id: &str, step: &StepInput, now: i64) -> Result<String> {
        let title = clean_title(&step.title, "step")?;
        let id = new_id();
        self.conn.execute(
            "INSERT INTO task_steps (id, task_id, kind, title, note, started_at, ended_at, remind_at, updated_at, deleted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?6, 0)",
            params![id, task_id, step.kind.as_str(), title, clean_note(step.note.as_deref()), now, step.remind_at],
        )?;
        Ok(id)
    }

    /// Before `task_id` becomes active: park whichever other task in its
    /// space is active.
    fn make_room(&self, task_id: &str, park: Option<&Park>, now: i64) -> Result<()> {
        let space = self.must_task(task_id)?.space;
        let Some(other) = self.active_task(space)? else { return Ok(()) };
        if other.id == task_id {
            return Ok(());
        }
        match park {
            None => bail!("“{}” is active; move it to the backlog or to waiting first", other.title),
            Some(Park::Backlog) => self.close_steps(&other.id, now),
            Some(Park::Waiting { title, remind_at }) => {
                self.close_steps(&other.id, now)?;
                let step = StepInput {
                    kind: StepKind::Waiting,
                    title: title.clone(),
                    note: None,
                    remind_at: *remind_at,
                };
                self.insert_step(&other.id, &step, now).map(drop)
            }
        }
    }

    /// Move the task on: end its current step and start `step`. Starts a
    /// backlog task, and reopens a done one. If this makes it active while
    /// another task is, that one is dealt with as `park` says (an error if
    /// `park` is `None`).
    pub fn advance_task(&self, id: &str, step: &StepInput, park: Option<&Park>) -> Result<Task> {
        self.with_tx(|s| {
            s.must_task(id)?;
            let now = stamp();
            if step.kind.stage() == Stage::Active {
                s.make_room(id, park, now)?;
            }
            s.close_steps(id, now)?;
            s.insert_step(id, step, now)?;
            s.conn.execute(
                "UPDATE tasks SET done = 0, done_at = NULL, updated_at = ?2 WHERE id = ?1 AND done = 1",
                params![id, now],
            )?;
            s.must_task(id)
        })
    }

    /// Put the task back in the backlog: end its current step (if done,
    /// reopen it).
    pub fn pause_task(&self, id: &str) -> Result<()> {
        self.with_tx(|s| {
            s.must_task(id)?;
            let now = stamp();
            s.close_steps(id, now)?;
            s.conn.execute(
                "UPDATE tasks SET done = 0, done_at = NULL, updated_at = ?2 WHERE id = ?1 AND done = 1",
                params![id, now],
            )?;
            Ok(())
        })
    }

    /// Finish the task: end its current step and mark it done.
    pub fn finish_task(&self, id: &str) -> Result<()> {
        self.with_tx(|s| {
            s.must_task(id)?;
            let now = stamp();
            s.close_steps(id, now)?;
            s.conn.execute(
                "UPDATE tasks SET done = 1, done_at = ?2, updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
            Ok(())
        })
    }

    /// Undo `finish_task`: the step it ended becomes current again, so the
    /// task returns to the stage it was in. If that would make a second task
    /// active, it goes to the backlog instead.
    pub fn unfinish_task(&self, id: &str) -> Result<Task> {
        self.with_tx(|s| {
            let task = s.must_task(id)?;
            if task.stage != Stage::Done {
                return Ok(task);
            }
            let now = stamp();
            s.conn.execute(
                "UPDATE tasks SET done = 0, done_at = NULL, updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
            // Finishing stamps the step and the task with the same time; a
            // step that ended earlier (a paused task) stays ended.
            let last = task.steps.last().filter(|p| p.ended_at.is_some() && p.ended_at == task.done_at);
            if let Some(last) = last {
                let clash = last.kind.stage() == Stage::Active && s.active_task(task.space)?.is_some();
                if !clash {
                    s.conn.execute(
                        "UPDATE task_steps SET ended_at = NULL, updated_at = ?2 WHERE id = ?1",
                        params![last.id, now],
                    )?;
                }
            }
            s.must_task(id)
        })
    }

    fn step(&self, id: &str) -> Result<Option<Step>> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {STEP_COLS} FROM task_steps WHERE id = ?1 AND deleted = 0"), [id], step_row)
            .optional()?)
    }

    /// Edit a step. Turning the open step from waiting into work makes the
    /// task active, so another active task must be parked first.
    pub fn update_step(
        &self,
        id: &str,
        kind: StepKind,
        title: &str,
        note: Option<&str>,
        remind_at: Option<i64>,
    ) -> Result<()> {
        let title = clean_title(title, "step")?;
        self.with_tx(|s| {
            let step = s.step(id)?.context("that step no longer exists")?;
            let task = s.must_task(&step.task_id)?;
            if step.ended_at.is_none() && task.stage != Stage::Done && kind.stage() == Stage::Active {
                s.make_room(&task.id, None, stamp())?;
            }
            s.conn.execute(
                "UPDATE task_steps SET kind = ?2, title = ?3, note = ?4, remind_at = ?5, updated_at = ?6
                 WHERE id = ?1",
                params![id, kind.as_str(), title, clean_note(note), remind_at, stamp()],
            )?;
            Ok(())
        })
    }

    /// Move (or clear) a step's reminder, e.g. "snooze until tomorrow".
    pub fn set_step_reminder(&self, id: &str, remind_at: Option<i64>) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE task_steps SET remind_at = ?2, updated_at = ?3 WHERE id = ?1 AND deleted = 0",
            params![id, remind_at, stamp()],
        )?;
        if n == 0 {
            bail!("that step no longer exists");
        }
        Ok(())
    }

    /// Remove a step. Removing the current step undoes the last move: the
    /// step before it becomes current again (unless that would make a
    /// second task active, in which case the task goes to the backlog).
    pub fn delete_step(&self, id: &str) -> Result<()> {
        self.with_tx(|s| {
            let Some(step) = s.step(id)? else { return Ok(()) };
            let task = s.must_task(&step.task_id)?;
            let now = stamp();
            s.conn.execute("UPDATE task_steps SET deleted = 1, updated_at = ?2 WHERE id = ?1", params![id, now])?;
            let was_current = step.ended_at.is_none() && task.stage != Stage::Done;
            let prev = task.steps.iter().rev().find(|p| p.id != id);
            if let (true, Some(prev)) = (was_current, prev) {
                let clash = prev.kind.stage() == Stage::Active
                    && s.active_task(task.space)?.is_some_and(|a| a.id != task.id);
                if !clash {
                    s.conn.execute(
                        "UPDATE task_steps SET ended_at = NULL, updated_at = ?2 WHERE id = ?1",
                        params![prev.id, now],
                    )?;
                }
            }
            Ok(())
        })
    }

    /// Delete a task and its steps.
    pub fn delete_task(&self, id: &str) -> Result<()> {
        self.with_tx(|s| {
            let now = stamp();
            s.conn.execute(
                "UPDATE tasks SET deleted = 1, updated_at = ?2 WHERE (id = ?1 OR parent_id = ?1) AND deleted = 0",
                params![id, now],
            )?;
            s.conn.execute(
                "UPDATE task_steps SET deleted = 1, updated_at = ?2 WHERE task_id = ?1 AND deleted = 0",
                params![id, now],
            )?;
            Ok(())
        })
    }

    /// Reminders on open steps whose time is in `(from_ms, to_ms]`.
    pub fn task_reminders(&self, from_ms: i64, to_ms: i64) -> Result<Vec<TaskReminder>> {
        let mut st = self.conn.prepare(
            "SELECT t.id, t.title, s.id, s.kind, s.title, s.started_at FROM task_steps s
             JOIN tasks t ON t.id = s.task_id
             WHERE s.deleted = 0 AND s.ended_at IS NULL AND s.remind_at > ?1 AND s.remind_at <= ?2
               AND t.deleted = 0 AND t.done = 0
             ORDER BY s.remind_at",
        )?;
        let rows = st.query_map(params![from_ms, to_ms], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (task_id, task, step_id, kind, step, started) = row?;
            let since = fmt_age(to_ms - started);
            let (title, body) = if StepKind::parse(&kind) == Some(StepKind::Waiting) {
                (format!("Follow up: {task}"), format!("{step} · waiting {since}"))
            } else {
                (format!("Reminder: {task}"), format!("{step} · for {since}"))
            };
            out.push(TaskReminder { task_id, step_id, title, body });
        }
        Ok(out)
    }

    /// The first step reminder after `after_ms`.
    pub fn next_task_reminder(&self, after_ms: i64) -> Result<Option<i64>> {
        Ok(self.conn.query_row(
            "SELECT MIN(s.remind_at) FROM task_steps s JOIN tasks t ON t.id = s.task_id
             WHERE s.deleted = 0 AND s.ended_at IS NULL AND s.remind_at > ?1 AND t.deleted = 0 AND t.done = 0",
            [after_ms],
            |r| r.get(0),
        )?)
    }
}

/// "3d", "5h", "12m": how long, for reminders and reports.
pub fn fmt_age(ms: i64) -> String {
    let mins = (ms / 60_000).max(0);
    match mins {
        0 => "just now".into(),
        m if m < 60 => format!("{m}m"),
        m if m < 48 * 60 => format!("{}h", m / 60),
        m => format!("{}d", m / (24 * 60)),
    }
}

/// Local wall-clock time → Unix ms (a time skipped by DST moves an hour on).
pub fn local_ms(t: NaiveDateTime) -> i64 {
    Local
        .from_local_datetime(&t)
        .earliest()
        .or_else(|| Local.from_local_datetime(&(t + chrono::Duration::hours(1))).earliest())
        .map_or_else(|| Local::now().timestamp_millis(), |d| d.timestamp_millis())
}

fn local_date(ms: i64) -> Option<NaiveDate> {
    DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&Local).date_naive())
}

/// A status update on the tasks in `space` covering `from..=to` (local
/// dates), as plain text that reads well in WhatsApp (`*bold*`, bullets).
/// `now` is Unix ms.
pub fn report(store: &Store, space: Space, from: NaiveDate, to: NaiveDate, now: i64) -> Result<String> {
    let tasks = store.tasks(space, true)?;
    let in_range = |ms: i64| local_date(ms).is_some_and(|d| from <= d && d <= to);
    let mut out = String::new();

    let heading = if from == to {
        from.format("%a %-d %b").to_string()
    } else {
        format!("{} – {}", from.format("%-d %b"), to.format("%-d %b"))
    };
    writeln!(out, "*Update · {heading}*")?;

    let section = |out: &mut String, head: &str, lines: &[String]| -> std::fmt::Result {
        if lines.is_empty() {
            return Ok(());
        }
        write!(out, "\n{head}\n")?;
        for l in lines {
            writeln!(out, "• {l}")?;
        }
        Ok(())
    };

    // Finished in the period.
    let done: Vec<String> = tasks
        .iter()
        .filter(|t| t.stage == Stage::Done && t.done_at.is_some_and(in_range))
        .map(|t| t.title.clone())
        .collect();

    // Moved in the period: the steps finished, and where it is now.
    let mut moved = Vec::new();
    for t in tasks.iter().filter(|t| t.stage != Stage::Done) {
        let finished: Vec<&str> =
            t.steps.iter().filter(|s| s.ended_at.is_some_and(in_range)).map(|s| s.title.as_str()).collect();
        if finished.is_empty() {
            continue;
        }
        let mut line = format!("{}: {} ✓", t.title, finished.join(" ✓ → "));
        if let Some(cur) = t.current() {
            write!(line, " → {}", cur.title)?;
        }
        moved.push(line);
    }

    let now_lines: Vec<String> = tasks
        .iter()
        .filter(|t| t.stage == Stage::Active)
        .filter_map(|t| t.current().map(|s| format!("{} · {} ({})", t.title, s.title, fmt_age(now - s.started_at))))
        .collect();
    let waiting: Vec<String> = tasks
        .iter()
        .filter(|t| t.stage == Stage::Waiting)
        .filter_map(|t| t.current().map(|s| format!("{} · {} ({})", t.title, s.title, fmt_age(now - s.started_at))))
        .collect();
    let backlog = tasks.iter().filter(|t| t.stage == Stage::Backlog).count();

    section(&mut out, "✅ *Done*", &done)?;
    section(&mut out, "📈 *Progress*", &moved)?;
    section(&mut out, "🔨 *Working on*", &now_lines)?;
    section(&mut out, "⏳ *Waiting*", &waiting)?;
    if backlog > 0 {
        write!(out, "\n📋 Backlog: {backlog} task{}\n", if backlog == 1 { "" } else { "s" })?;
    }
    if done.is_empty() && moved.is_empty() && now_lines.is_empty() && waiting.is_empty() {
        writeln!(out, "\nNothing moved.")?;
    }
    Ok(out.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Store {
        fn add_task_w(&self, title: &str) -> Result<Task> {
            self.add_task(title, Space::Work)
        }
    }

    fn step(kind: StepKind, title: &str) -> StepInput {
        StepInput { kind, title: title.into(), note: None, remind_at: None }
    }

    #[test]
    fn stages_follow_steps() {
        let s = Store::open_in_memory().unwrap();
        let t = s.add_task_w("CBE core integration").unwrap();
        assert_eq!(t.stage, Stage::Backlog);

        let t = s.advance_task(&t.id, &step(StepKind::Work, "Coding"), None).unwrap();
        assert_eq!(t.stage, Stage::Active);
        assert_eq!(t.current().unwrap().title, "Coding");

        let t = s.advance_task(&t.id, &step(StepKind::Waiting, "Waiting for deployment"), None).unwrap();
        assert_eq!(t.stage, Stage::Waiting);
        assert_eq!(t.steps.len(), 2);
        assert!(t.steps[0].ended_at.is_some());

        s.finish_task(&t.id).unwrap();
        let t = s.task(&t.id).unwrap().unwrap();
        assert_eq!(t.stage, Stage::Done);
        assert!(t.current().is_none());

        // Reopened by a new step.
        let t = s.advance_task(&t.id, &step(StepKind::Issue, "Bug found"), None).unwrap();
        assert_eq!(t.stage, Stage::Active);
    }

    #[test]
    fn only_one_active() {
        let s = Store::open_in_memory().unwrap();
        let a = s.add_task_w("A").unwrap();
        let b = s.add_task_w("B").unwrap();
        s.advance_task(&a.id, &step(StepKind::Work, "Coding"), None).unwrap();
        assert!(s.advance_task(&b.id, &step(StepKind::Work, "Coding"), None).is_err());

        // Waiting doesn't need room.
        s.advance_task(&b.id, &step(StepKind::Waiting, "Waiting for specs"), None).unwrap();

        let park = Park::Waiting { title: "Waiting for review".into(), remind_at: Some(5) };
        s.advance_task(&b.id, &step(StepKind::Work, "Coding"), Some(&park)).unwrap();
        let a = s.task(&a.id).unwrap().unwrap();
        assert_eq!(a.stage, Stage::Waiting);
        assert_eq!(a.current().unwrap().title, "Waiting for review");
        assert_eq!(s.active_task(Space::Work).unwrap().unwrap().id, b.id);

        s.advance_task(&a.id, &step(StepKind::Testing, "Testing"), Some(&Park::Backlog)).unwrap();
        assert_eq!(s.task(&b.id).unwrap().unwrap().stage, Stage::Backlog);
    }

    #[test]
    fn deleting_current_step_undoes() {
        let s = Store::open_in_memory().unwrap();
        let t = s.add_task_w("T").unwrap();
        s.advance_task(&t.id, &step(StepKind::Work, "Coding"), None).unwrap();
        let t = s.advance_task(&t.id, &step(StepKind::Waiting, "Deploy"), None).unwrap();
        s.delete_step(&t.current().unwrap().id).unwrap();
        let t = s.task(&t.id).unwrap().unwrap();
        assert_eq!(t.stage, Stage::Active);
        assert_eq!(t.current().unwrap().title, "Coding");
    }

    #[test]
    fn unfinish_restores_the_stage() {
        let s = Store::open_in_memory().unwrap();
        let t = s.add_task_w("T").unwrap();
        let mut w = step(StepKind::Waiting, "Waiting for deployment");
        w.remind_at = Some(5);
        s.advance_task(&t.id, &w, None).unwrap();
        s.finish_task(&t.id).unwrap();
        let t = s.unfinish_task(&t.id).unwrap();
        assert_eq!(t.stage, Stage::Waiting);
        assert_eq!(t.done_at, None);
        assert_eq!(t.current().unwrap().remind_at, Some(5));

        // Never started: back to the backlog.
        let b = s.add_task_w("B").unwrap();
        s.finish_task(&b.id).unwrap();
        assert_eq!(s.unfinish_task(&b.id).unwrap().stage, Stage::Backlog);

        // Another task became active meanwhile: no second active one.
        s.advance_task(&t.id, &step(StepKind::Work, "Coding"), None).unwrap();
        s.finish_task(&t.id).unwrap();
        s.advance_task(&b.id, &step(StepKind::Work, "Coding"), None).unwrap();
        assert_eq!(s.unfinish_task(&t.id).unwrap().stage, Stage::Backlog);
        assert_eq!(s.active_task(Space::Work).unwrap().unwrap().id, b.id);
    }

    #[test]
    fn spaces_keep_tasks_apart() {
        let s = Store::open_in_memory().unwrap();
        let w = s.add_task("Deploy", Space::Work).unwrap();
        let p = s.add_task("Dentist", Space::Private).unwrap();
        assert_eq!(p.space, Space::Private);
        assert_eq!(s.tasks(Space::Work, true).unwrap().iter().map(|t| &t.title).collect::<Vec<_>>(), ["Deploy"]);
        assert_eq!(s.tasks(Space::Private, true).unwrap().iter().map(|t| &t.title).collect::<Vec<_>>(), ["Dentist"]);

        // One active task per space.
        s.advance_task(&w.id, &step(StepKind::Work, "Coding"), None).unwrap();
        s.advance_task(&p.id, &step(StepKind::Work, "Call"), None).unwrap();
        assert_eq!(s.active_task(Space::Work).unwrap().unwrap().id, w.id);
        assert_eq!(s.active_task(Space::Private).unwrap().unwrap().id, p.id);

        // Moving an active task needs room on the other side.
        assert!(s.set_task_space(&p.id, Space::Work).is_err());
        s.pause_task(&p.id).unwrap();
        s.set_task_space(&p.id, Space::Work).unwrap();
        assert_eq!(s.tasks(Space::Work, true).unwrap().len(), 2);
        assert_eq!(s.done_task_count(Space::Private).unwrap(), 0);

        // The report covers one space.
        let x = s.add_task("Gym plan", Space::Private).unwrap();
        s.advance_task(&x.id, &step(StepKind::Work, "Writing"), None).unwrap();
        let today = Local::now().date_naive();
        let r = report(&s, Space::Work, today, today, stamp()).unwrap();
        assert!(r.contains("Deploy") && !r.contains("Gym plan"), "{r}");
        assert!(report(&s, Space::Private, today, today, stamp()).unwrap().contains("Gym plan"));
    }

    #[test]
    fn reminders_and_subtasks() {
        let s = Store::open_in_memory().unwrap();
        let t = s.add_task_w("T").unwrap();
        let mut w = step(StepKind::Waiting, "Waiting for deployment");
        w.remind_at = Some(stamp() + 1000);
        s.advance_task(&t.id, &w, None).unwrap();
        let now = stamp();
        assert_eq!(s.task_reminders(now - 10, now + 5000).unwrap().len(), 1);
        assert!(s.task_reminders(now + 5000, now + 9000).unwrap().is_empty());
        assert!(s.next_task_reminder(now).unwrap().is_some());

        // Old subtasks are dropped.
        s.conn
            .execute(
                "INSERT INTO tasks (id, parent_id, title, done, created_at, updated_at) VALUES ('x', ?1, 's', 0, 0, 0)",
                [&t.id],
            )
            .unwrap();
        s.drop_subtasks().unwrap();
        assert_eq!(s.tasks(Space::Work, true).unwrap().len(), 1);
    }

    #[test]
    fn report_text() {
        let s = Store::open_in_memory().unwrap();
        let t = s.add_task_w("CBE core integration").unwrap();
        s.advance_task(&t.id, &step(StepKind::Work, "Coding"), None).unwrap();
        s.advance_task(&t.id, &step(StepKind::Waiting, "Waiting for deployment"), None).unwrap();
        s.add_task_w("Later").unwrap();
        let today = Local::now().date_naive();
        let r = report(&s, Space::Work, today, today, stamp()).unwrap();
        assert!(r.contains("CBE core integration: Coding ✓ → Waiting for deployment"), "{r}");
        assert!(r.contains("⏳ *Waiting*"), "{r}");
        assert!(r.contains("Backlog: 1 task"), "{r}");
    }
}
