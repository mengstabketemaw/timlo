use planner_core::{Stage, StepInput, StepKind, Store};

fn step(kind: StepKind, title: &str) -> StepInput {
    StepInput { kind, title: title.into(), note: None, remind_at: None }
}

#[test]
fn tasks_order_notes_and_hiding_done() {
    let s = Store::open_in_memory().unwrap();
    let a = s.add_task("  Buy groceries ").unwrap();
    assert_eq!(a.title, "Buy groceries");
    std::thread::sleep(std::time::Duration::from_millis(2));
    let b = s.add_task("Plan trip").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    let c = s.add_task("Ship it").unwrap();
    assert!(s.add_task("   ").is_err());

    // Active, then waiting, then the backlog newest first.
    s.advance_task(&a.id, &step(StepKind::Waiting, "Waiting for the shop"), None).unwrap();
    s.advance_task(&b.id, &step(StepKind::Work, "Booking"), None).unwrap();
    let list = s.tasks(false).unwrap();
    assert_eq!(list.iter().map(|t| t.stage).collect::<Vec<_>>(), [Stage::Active, Stage::Waiting, Stage::Backlog]);
    assert_eq!(list[2].id, c.id);

    s.update_task(&b.id, "Plan the trip", Some("Flights\nHotel\n\n")).unwrap();
    s.update_task(&a.id, "Buy groceries", Some("   ")).unwrap();
    assert_eq!(s.task(&b.id).unwrap().unwrap().notes.as_deref(), Some("Flights\nHotel"));
    assert_eq!(s.task(&a.id).unwrap().unwrap().notes, None);

    // Done tasks are hidden unless asked for.
    s.finish_task(&a.id).unwrap();
    assert_eq!(s.tasks(false).unwrap().len(), 2);
    assert_eq!(s.done_task_count().unwrap(), 1);
    let all = s.tasks(true).unwrap();
    assert_eq!(all.len(), 3);
    assert!(all[2].stage == Stage::Done && all[2].done_at.is_some());
    s.pause_task(&a.id).unwrap();
    assert_eq!(s.task(&a.id).unwrap().unwrap().stage, Stage::Backlog);

    // Deleting a task takes its steps with it.
    s.delete_task(&b.id).unwrap();
    assert!(s.task(&b.id).unwrap().is_none());
    assert!(s.active_task().unwrap().is_none());
    assert_eq!(s.tasks(true).unwrap().len(), 2);
}

#[test]
fn task_changes_are_queued_for_sync() {
    let s = Store::open_in_memory().unwrap();
    let t = s.add_task("Call mum").unwrap();
    s.advance_task(&t.id, &step(StepKind::Work, "Dialling"), None).unwrap();
    s.finish_task(&t.id).unwrap();
    let pending = s.sync_pending(10).unwrap();
    let row = pending.iter().find(|p| p.table == "tasks").expect("queued");
    assert_eq!(row.row["title"], "Call mum");
    assert_eq!(row.row["done"], 1);
    let st = pending.iter().find(|p| p.table == "task_steps").expect("step queued");
    assert_eq!(st.row["kind"], "work");
    assert!(st.row["ended_at"].is_number());
}
