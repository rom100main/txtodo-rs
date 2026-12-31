use std::sync::Arc;
use txtodo::extension::ExtensionHandler;
use txtodo::*;

#[test]
fn round_trip_simple() {
    let s = TodoTxtSerializer::new();
    let line = "Call Mom +Family @phone";
    let p = TodoTxtParser::new();
    let tasks = p.parse_file(line).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, line);
}

#[test]
fn round_trip_with_priority_and_date() {
    let s = TodoTxtSerializer::new();
    let p = TodoTxtParser::new();
    let line = "(A) 2023-10-24 Call Mom +Family @phone";
    let tasks = p.parse_file(line).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, line);
}

#[test]
fn round_trip_completed_with_priority_and_dates() {
    let s = TodoTxtSerializer::new();
    let p = TodoTxtParser::new();
    let line = "x 2023-10-25 (A) 2023-10-24 Call Mom";
    let tasks = p.parse_file(line).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, line);
}

#[test]
fn round_trip_subtask() {
    let s = TodoTxtSerializer::new();
    let p = TodoTxtParser::new();
    let content = "Parent\n    Child";
    let tasks = p.parse_file(content).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, content);
}

#[test]
fn round_trip_with_extension() {
    let s = TodoTxtSerializer::new();
    let p = TodoTxtParser::new();
    let line = "Task due:2024-01-15";
    let tasks = p.parse_file(line).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, line);
}

#[test]
fn round_trip_custom_extension() {
    let mut handler = ExtensionHandler::new();
    handler
        .add_extension(
            TodoTxtExtension::new("estimate")
                .with_parser(Arc::new(|v: &str| {
                    let n: f64 = v.trim_end_matches('h').parse().unwrap();
                    Ok(ExtensionValue::Number(n))
                }))
                .with_serializer(Arc::new(|v: &ExtensionValue| Ok(format!("{v}h")))),
        )
        .unwrap();
    let s = TodoTxtSerializer::with_handler(handler.clone());
    let p = TodoTxtParser::with_handler(handler);
    let line = "Task estimate:2h";
    let tasks = p.parse_file(line).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, line);
}

#[test]
fn completed_no_priority_serialization() {
    let s = TodoTxtSerializer::new();
    let p = TodoTxtParser::new();
    let t = p.parse_line("x 2023-10-25 Task").unwrap();
    let out = s.serialize_task(&t).unwrap();
    assert_eq!(out[0], "x 2023-10-25 Task");
}

#[test]
fn empty_lines_skipped_in_round_trip() {
    let s = TodoTxtSerializer::new();
    let p = TodoTxtParser::new();
    let content = "Task 1\n\nTask 2";
    let tasks = p.parse_file(content).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, "Task 1\nTask 2");
}

#[test]
fn extension_at_start_not_duplicated() {
    let s = TodoTxtSerializer::new();
    let p = TodoTxtParser::new();
    let line = "n:2 blabla";
    let tasks = p.parse_file(line).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, "n:2 blabla");
}

#[test]
fn extension_in_middle_preserves_position() {
    let s = TodoTxtSerializer::new();
    let p = TodoTxtParser::new();
    let line = "Some text due:2024-01-15 some text";
    let tasks = p.parse_file(line).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, line);
}

#[test]
fn custom_serializer_preserves_position() {
    let mut handler = ExtensionHandler::new();
    handler
        .add_extension(
            TodoTxtExtension::new("estimate")
                .with_parser(Arc::new(|v: &str| {
                    let n: f64 = v.trim_end_matches('h').parse().unwrap();
                    Ok(ExtensionValue::Number(n))
                }))
                .with_serializer(Arc::new(|v: &ExtensionValue| Ok(format!("{v}h")))),
        )
        .unwrap();
    let s = TodoTxtSerializer::with_handler(handler.clone());
    let p = TodoTxtParser::with_handler(handler);
    let line = "Some text estimate:2 more text";
    let tasks = p.parse_file(line).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, "Some text estimate:2h more text");
}

#[test]
fn multiple_extensions_preserve_position() {
    let s = TodoTxtSerializer::new();
    let p = TodoTxtParser::new();
    let line = "Task due:2024-01-15 more text pri:high end";
    let tasks = p.parse_file(line).unwrap();
    let out = s.serialize_tasks(&tasks).unwrap();
    assert_eq!(out, line);
}

fn round_trip(content: &str) -> String {
    let tasks = TodoTxtParser::new().parse_file(content).unwrap();
    TodoTxtSerializer::new().serialize_tasks(&tasks).unwrap()
}

#[test]
fn description_starting_with_a_symbol_or_an_accent_is_serialized() {
    for line in [
        "@phone Call Mom due:2024-01-15",
        "École due:2024-01-15",
        "- Call Mom due:2024-01-15",
        "📞 Call Mom due:2024-01-15",
    ] {
        assert_eq!(round_trip(line), line);
    }
}

#[test]
fn unchanged_extension_keeps_its_original_text() {
    for line in ["Call Mom tel:0612345678", "Task v:1.10 ok:YES w:(1) n:nan"] {
        assert_eq!(round_trip(line), line);
    }
}

#[test]
fn changed_extension_is_replaced_in_place() {
    let mut task = TodoTxtParser::new()
        .parse_line("Task n:01 tel:0612 end")
        .unwrap();
    task.extensions
        .insert("n".to_string(), ExtensionValue::Number(2.0));
    let out = TodoTxtSerializer::new().serialize_task(&task).unwrap();
    assert_eq!(out, ["Task n:2 tel:0612 end"]);
}

#[test]
fn text_replaces_a_number_with_the_same_digits() {
    let mut task = TodoTxtParser::new().parse_line("Book id:000123").unwrap();
    task.extensions
        .insert("id".to_string(), ExtensionValue::String("123".to_string()));
    let out = TodoTxtSerializer::new().serialize_task(&task).unwrap();
    assert_eq!(out, ["Book id:123"]);
}

#[test]
fn repeated_extension_key_keeps_every_value() {
    let line = "Compare http://a.com http://b.com";
    assert_eq!(round_trip(line), line);

    let mut task = TodoTxtParser::new().parse_line(line).unwrap();
    task.extensions.insert(
        "http".to_string(),
        ExtensionValue::String("//c.com".to_string()),
    );
    let out = TodoTxtSerializer::new().serialize_task(&task).unwrap();
    assert_eq!(out, ["Compare http://a.com http://c.com"]);
}
