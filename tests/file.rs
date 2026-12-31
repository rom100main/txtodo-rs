use txtodo::*;

fn load(content: &str) -> TodoTxt {
    let mut t = TodoTxt::new(TodoOptions::default()).unwrap();
    t.load_str(content);
    t
}

const MIXED: &str = "\r\n(A)  Call  Mom tel:0612 \r\n\r\n2026-02-31 Trip\r\n\t@home École due:2026-05-01\r\n\t\tx 2026-01-02 Pack http://a.com http://b.com\nEnd";

#[test]
fn text_is_kept_as_written() {
    for content in ["", "\n", "A", "A\n", "\nA\n\n", "2026-02-31 Trip", MIXED] {
        assert_eq!(load(content).to_text().unwrap(), content);
    }
}

#[test]
fn an_edit_changes_only_its_own_line() {
    let mut t = load(MIXED);
    t.update(
        1,
        TaskPatch {
            priority: Some(Some(Priority('B'))),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        t.to_text().unwrap(),
        MIXED.replace("\t@home", "\t(B) @home")
    );
    t.update(
        1,
        TaskPatch {
            priority: Some(None),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t.to_text().unwrap(), MIXED);

    t.unmark([2]).unwrap();
    assert_eq!(
        t.to_text().unwrap(),
        MIXED.replace("x 2026-01-02 Pack", "Pack")
    );
}

#[test]
fn added_and_inserted_lines_use_the_line_ending_of_the_file() {
    let mut t = load(MIXED);
    t.add("New").unwrap();
    assert_eq!(t.to_text().unwrap(), format!("{MIXED}\r\nNew\r\n"));

    let mut t = load("A\r\nB");
    t.insert(1, "New").unwrap();
    assert_eq!(t.to_text().unwrap(), "A\r\nNew\r\nB");
}

#[test]
fn an_unreadable_line_is_kept_with_its_subtasks() {
    let mut t =
        load("Trip\n  Pack\n  2026-02-31 Broken\n    Socks\n2026-02-31 Broken\n  Call\nEnd");
    assert_eq!(t.errors().len(), 2);
    t.remove([0]).unwrap();
    assert_eq!(
        t.to_text().unwrap(),
        "  2026-02-31 Broken\n2026-02-31 Broken\n  Call\nEnd"
    );
    t.add("New").unwrap();
    assert!(t.to_text().unwrap().ends_with("  Call\nEnd\nNew\n"));
}

#[test]
fn removing_the_last_line_keeps_the_ending_of_the_line_above() {
    let mut t = load("A\nB");
    t.remove([1]).unwrap();
    assert_eq!(t.to_text().unwrap(), "A\n");
}

#[test]
fn insert_goes_above_the_task_at_the_index() {
    let mut t = load("# Notes\n\nA\n2026-02-31 Broken\nB\n");
    t.insert(2, "New").unwrap();
    assert_eq!(
        t.to_text().unwrap(),
        "# Notes\n\nA\n2026-02-31 Broken\nNew\nB\n"
    );
    assert_eq!(t.list()[2].line_number, Some(5));
    assert_eq!(t.list()[3].line_number, Some(6));
}

#[test]
fn sorting_loses_no_line() {
    let mut t = load("B\n\n2026-02-31 Broken\nA\n");
    t.sort(&by_description());
    assert_eq!(t.to_text().unwrap(), "\n2026-02-31 Broken\nA\nB\n");
}

fn by_description() -> TaskSorter {
    TaskSorts::by_description(SortDirection::Asc)
}

#[test]
fn sorting_keeps_the_same_tree_in_the_text() {
    let mut t = load("2026-02-31 Trip\n  Pack\nCall");
    t.sort(&by_description());
    assert_eq!(t.to_text().unwrap(), "2026-02-31 Trip\nCall\nPack\n");
    t.insert(0, "New").unwrap();
    t.remove([1]).unwrap();
    assert_eq!(t.to_text().unwrap(), "2026-02-31 Trip\nNew\nPack\n");

    let mut t = load("Trip\n\t\tShoes\n\tPack\n\t\tSocks\n");
    t.sort(&by_description());
    assert_eq!(t.to_text().unwrap(), "Trip\n\tPack\n\t\tSocks\n\tShoes\n");
}

#[test]
fn a_task_added_below_an_unreadable_line_has_no_parent() {
    let mut t = load("Call\n2026-02-31 Trip");
    t.add("  Pack").unwrap();
    t.remove([0]).unwrap();
    assert_eq!(t.to_text().unwrap(), "2026-02-31 Trip\n  Pack\n");
}

#[test]
fn a_task_from_another_file_takes_the_line_ending() {
    for (from, to) in [("\r\n", "\r\n"), ("\r\n", "\n"), ("\n", "\r\n")] {
        let task = load(&format!("Call{from}  Ana{from}")).tasks[0].clone();
        let content = format!("A{to}B{to}");
        let mut t = load(&content);
        t.insert(1, task.clone()).unwrap();
        t.add(task).unwrap();
        assert_eq!(
            t.to_text().unwrap(),
            format!("A{to}Call{to}  Ana{to}B{to}Call{to}  Ana{to}")
        );
    }
}

#[test]
fn loading_and_saving_a_file_with_an_unreadable_line_keeps_it() {
    let path = std::env::temp_dir().join(format!("txtodo-file-{}.txt", std::process::id()));
    std::fs::write(&path, "Water\n2026-02-31 Trip\nCall Ana\n").unwrap();
    let mut t = TodoTxt::new(TodoOptions {
        file_path: Some(path.to_str().unwrap().to_string()),
        auto_save: true,
        ..Default::default()
    })
    .unwrap();
    t.load(None).unwrap();
    t.add("Milk").unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(saved, "Water\n2026-02-31 Trip\nCall Ana\nMilk\n");
}

#[test]
fn an_update_that_reads_as_another_task_is_refused() {
    let clear_priority = || TaskPatch {
        priority: Some(None),
        ..Default::default()
    };
    let describe = |text: &str| TaskPatch {
        description: Some(text.to_string()),
        ..Default::default()
    };
    for (content, patch) in [
        ("x (A) 2026-01-01 Trip", clear_priority()),
        (
            "2026-01-01 Trip",
            TaskPatch {
                completed: Some(true),
                ..Default::default()
            },
        ),
        ("Trip", describe("")),
        ("Trip", describe("Trip\nCall")),
        ("Trip", describe("x Trip")),
        ("Trip", describe("Trip due:2026-02-31")),
    ] {
        let mut t = load(content);
        assert!(t.update(0, patch).is_err(), "{content}");
        assert_eq!(t.to_text().unwrap(), content);
    }
}

#[test]
fn a_subtask_is_indented_like_its_siblings() {
    for (content, line, expected) in [
        ("A\n  B\n\tC\nD", "New", "A\n  New\n  B\n\tC\nD"),
        ("A\r\n\r\nB\r\n", "New", "A\r\n    New\r\n\r\nB\r\n"),
        ("A", " New", "A\n New"),
    ] {
        let mut t = load(content);
        t.add_subtask(0, line).unwrap();
        assert_eq!(t.to_text().unwrap(), expected);
        assert_eq!(t.list()[1].parent().unwrap().description, "A");
    }
    let mut t = load("A\n\tB");
    t.add_subtask(-1, " New").unwrap();
    assert_eq!(t.to_text().unwrap(), "A\n\tB\n\t New");
    for line in ["", "One\nTwo", "2026-02-31 Broken"] {
        assert!(t.add_subtask(0, line).is_err());
    }
}

#[test]
fn a_completed_task_can_be_reopened() {
    let mut t = load("x 2026-01-01 Pay\n");
    let patch = TaskPatch {
        completed: Some(false),
        ..Default::default()
    };
    t.update(0, patch).unwrap();
    assert_eq!(t.to_text().unwrap(), "Pay\n");
}
