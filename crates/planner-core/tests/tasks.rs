use planner_core::{Space, Stage, StepInput, StepKind, Store};

const W: Space = Space::Work;

fn step(kind: StepKind, title: &str) -> StepInput {
    StepInput { kind, title: title.into(), note: None, remind_at: None }
}

#[test]
fn tasks_order_notes_and_hiding_done() {
    let s = Store::open_in_memory().unwrap();
    let a = s.add_task("  Buy groceries ", W).unwrap();
    assert_eq!(a.title, "Buy groceries");
    std::thread::sleep(std::time::Duration::from_millis(2));
    let b = s.add_task("Plan trip", W).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    let c = s.add_task("Ship it", W).unwrap();
    assert!(s.add_task("   ", W).is_err());

    // Active, then waiting, then the backlog newest first.
    s.advance_task(&a.id, &step(StepKind::Waiting, "Waiting for the shop"), None).unwrap();
    s.advance_task(&b.id, &step(StepKind::Work, "Booking"), None).unwrap();
    let list = s.tasks(W, false).unwrap();
    assert_eq!(list.iter().map(|t| t.stage).collect::<Vec<_>>(), [Stage::Active, Stage::Waiting, Stage::Backlog]);
    assert_eq!(list[2].id, c.id);

    s.update_task(&b.id, "Plan the trip", Some("Flights\nHotel\n\n")).unwrap();
    s.update_task(&a.id, "Buy groceries", Some("   ")).unwrap();
    assert_eq!(s.task(&b.id).unwrap().unwrap().notes.as_deref(), Some("Flights\nHotel"));
    assert_eq!(s.task(&a.id).unwrap().unwrap().notes, None);

    // Done tasks are hidden unless asked for.
    s.finish_task(&a.id).unwrap();
    assert_eq!(s.tasks(W, false).unwrap().len(), 2);
    assert_eq!(s.done_task_count(W).unwrap(), 1);
    let all = s.tasks(W, true).unwrap();
    assert_eq!(all.len(), 3);
    assert!(all[2].stage == Stage::Done && all[2].done_at.is_some());
    s.pause_task(&a.id).unwrap();
    assert_eq!(s.task(&a.id).unwrap().unwrap().stage, Stage::Backlog);

    // Deleting a task takes its steps with it.
    s.delete_task(&b.id).unwrap();
    assert!(s.task(&b.id).unwrap().is_none());
    assert!(s.active_task(W).unwrap().is_none());
    assert_eq!(s.tasks(W, true).unwrap().len(), 2);
}

#[test]
fn task_changes_are_queued_for_sync() {
    let s = Store::open_in_memory().unwrap();
    let t = s.add_task("Call mum", W).unwrap();
    s.advance_task(&t.id, &step(StepKind::Work, "Dialling"), None).unwrap();
    s.finish_task(&t.id).unwrap();
    let pending = s.sync_pending(10).unwrap();
    let row = pending.iter().find(|p| p.table == "tasks").expect("queued");
    assert_eq!(row.row["title"], "Call mum");
    assert_eq!(row.row["done"], 1);
    let st = pending.iter().find(|p| p.table == "task_steps").expect("step queued");
    assert_eq!(st.row["kind"], "work");
    assert!(st.row["ended_at"].is_number());
    assert_eq!(row.row["space"], "work");
}

#[test]
fn rows_from_a_server_without_spaces_keep_the_local_space() {
    let s = Store::open_in_memory().unwrap();
    let t = s.add_task("Dentist", Space::Private).unwrap();
    let mut row = s.sync_pending(10).unwrap().into_iter().find(|p| p.table == "tasks").unwrap().row;
    row.remove("space");
    row.insert("title".into(), "Dentist at 3".into());
    row.insert("updated_at".into(), (t.updated_at + 1).into());
    assert_eq!(s.sync_apply("tasks", &[row.clone()]).unwrap(), 1);
    let t = s.task(&t.id).unwrap().unwrap();
    assert_eq!((t.title.as_str(), t.space), ("Dentist at 3", Space::Private));

    // A task new to this device, without a space: work.
    row.insert("id".into(), "other".into());
    s.sync_apply("tasks", &[row]).unwrap();
    assert_eq!(s.task("other").unwrap().unwrap().space, Space::Work);
}
