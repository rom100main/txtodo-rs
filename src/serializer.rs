use crate::date_utils;
use crate::error::TxtodoError;
use crate::extension::ExtensionHandler;
use crate::task::Task;

/// Serializer that converts [`Task`]s back into the todo.txt format.
///
/// Supports custom [`ExtensionHandler`]s for serializing extension key-value pairs.
///
/// # Examples
///
/// ```
/// # use txtodo::*;
/// # fn main() -> Result<(), TxtodoError> {
/// let parser = TodoTxtParser::new();
/// let tasks = parser.parse_file("(A) 2024-01-15 Buy milk @home +shopping")?;
/// let serializer = TodoTxtSerializer::new();
/// let output = serializer.serialize_tasks(&tasks)?;
/// assert!(output.contains("Buy milk"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct TodoTxtSerializer {
    handler: ExtensionHandler,
}

impl Default for TodoTxtSerializer {
    fn default() -> Self {
        Self::new()
    }
}

impl TodoTxtSerializer {
    /// Creates a new serializer with default settings (no extensions).
    #[must_use]
    pub fn new() -> Self {
        Self {
            handler: ExtensionHandler::new(),
        }
    }

    /// Creates a new serializer with a custom [`ExtensionHandler`].
    #[must_use]
    pub fn with_handler(handler: ExtensionHandler) -> Self {
        Self { handler }
    }

    /// Returns a reference to the serializer's [`ExtensionHandler`].
    #[must_use]
    pub fn handler(&self) -> &ExtensionHandler {
        &self.handler
    }

    /// Serializes a slice of [`Task`]s into a single todo.txt string.
    ///
    /// Each task (including its subtasks) is rendered on its own line,
    /// with subtasks indented according to their nesting level.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError::Serialization`] if any task fails to serialize.
    pub fn serialize_tasks(&self, tasks: &[Task]) -> Result<String, TxtodoError> {
        let mut lines: Vec<String> = Vec::new();
        for task in tasks {
            lines.extend(self.serialize_task(task)?);
        }
        Ok(lines.join("\n"))
    }

    /// Serializes a single [`Task`] (and its subtasks) into a list of lines.
    ///
    /// Returns one line per task/subtask, with indentation reflecting the subtask hierarchy.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError::Serialization`] if the task or any of its subtasks fail to serialize.
    pub fn serialize_task(&self, task: &Task) -> Result<Vec<String>, TxtodoError> {
        let mut out = Vec::new();
        match self.serialize_line(task) {
            Ok(line) => out.push(line),
            Err(e) => {
                return Err(TxtodoError::Serialization {
                    message: format!("Failed to serialize task: {e}"),
                });
            }
        }
        for sub in &task.subtasks {
            match self.serialize_task(sub) {
                Ok(lines) => out.extend(lines),
                Err(e) => {
                    return Err(TxtodoError::Serialization {
                        message: format!("Failed to serialize subtask: {e}"),
                    });
                }
            }
        }
        Ok(out)
    }

    /// Serializes one task without its subtasks, with the whitespace around its original line.
    pub(crate) fn serialize_line(&self, task: &Task) -> Result<String, TxtodoError> {
        let mut prefix_parts: Vec<String> = Vec::new();
        if task.completed {
            prefix_parts.push("x".to_string());
            if let Some(d) = task.completion_date {
                prefix_parts.push(date_utils::format_date(d));
            }
            if let Some(p) = task.priority {
                prefix_parts.push(p.to_string());
            }
            if let Some(d) = task.creation_date {
                prefix_parts.push(date_utils::format_date(d));
            }
        } else {
            if let Some(p) = task.priority {
                prefix_parts.push(p.to_string());
            }
            if let Some(d) = task.creation_date {
                prefix_parts.push(date_utils::format_date(d));
            }
        }

        // Description with extensions replaced in-place
        let mut description = task.description.clone();
        let written = self
            .handler
            .parse_extensions(&description, None)
            .unwrap_or_default();
        let serialized_exts = self
            .handler
            .serialize_extensions(&task.extensions, &written)?;
        for ext_token in &serialized_exts {
            description = replace_extension_token(&description, ext_token);
        }
        let line = if prefix_parts.is_empty() {
            description.trim_start().to_string()
        } else {
            format!("{} {description}", prefix_parts.join(" "))
        };
        let end = &task.raw[task.raw.trim_end().len()..];
        Ok(format!("{}{}{end}", indentation(task), line.trim_end()))
    }
}

/// The whitespace in front of a task, as written in its original line for as much as its level allows.
pub(crate) fn indentation(task: &Task) -> String {
    let written = task.raw.chars().take_while(|c| c.is_whitespace());
    let spaces = std::iter::repeat(' ');
    written.chain(spaces).take(task.indent_level).collect()
}

fn replace_extension_token(text: &str, new_token: &str) -> String {
    let Some((key, _)) = new_token.split_once(':') else {
        return text.to_string();
    };
    // A repeated key keeps the value of its last token, so that token is the one to replace.
    let mut last = None;
    let mut start = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let token = word.trim_end();
        let value = token
            .strip_prefix(key)
            .and_then(|rest| rest.strip_prefix(':'));
        if value.is_some_and(|value| !value.is_empty()) {
            last = Some((start, start + token.len()));
        }
        start += word.len();
    }
    match last {
        Some((start, end)) => format!("{}{new_token}{}", &text[..start], &text[end..]),
        None => text.to_string(),
    }
}
