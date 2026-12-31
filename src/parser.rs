use crate::date_utils;
use crate::error::TxtodoError;
use crate::extension::ExtensionHandler;
use crate::task::Priority;
use crate::task::Task;
use indexmap::IndexMap;
use std::ptr::NonNull;

/// Parser that converts raw todo.txt content into [`Task`]s.
///
/// Supports custom [`ExtensionHandler`]s for parsing extension key-value pairs and optional hierarchical subtask handling.
///
/// # Examples
///
/// ```
/// # use txtodo::*;
/// # fn main() -> Result<(), TxtodoError> {
/// let parser = TodoTxtParser::new();
/// let tasks = parser.parse_file("(A) 2024-01-15 Buy milk @home +shopping")?;
/// assert_eq!(tasks.len(), 1);
/// assert!(tasks[0].description.contains("Buy milk"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct TodoTxtParser {
    handler: ExtensionHandler,
    handle_subtasks: bool,
}

impl Default for TodoTxtParser {
    fn default() -> Self {
        Self::new()
    }
}

impl TodoTxtParser {
    /// Creates a new parser with default settings (no extensions, subtasks enabled).
    #[must_use]
    pub fn new() -> Self {
        Self {
            handler: ExtensionHandler::new(),
            handle_subtasks: true,
        }
    }

    /// Creates a new parser with a custom [`ExtensionHandler`].
    ///
    /// Subtask handling is enabled by default.
    #[must_use]
    pub fn with_handler(handler: ExtensionHandler) -> Self {
        Self {
            handler,
            handle_subtasks: true,
        }
    }

    #[must_use]
    pub(crate) fn with_options(handler: ExtensionHandler, handle_subtasks: bool) -> Self {
        Self {
            handler,
            handle_subtasks,
        }
    }

    /// Returns a reference to the parser's [`ExtensionHandler`].
    #[must_use]
    pub fn handler(&self) -> &ExtensionHandler {
        &self.handler
    }

    /// Parses the full contents of a todo.txt file into a list of [`Task`]s.
    ///
    /// When subtask handling is enabled (the default),
    /// tasks are assembled into a hierarchy based on indentation.
    /// Blank lines produce empty separator tasks.
    ///
    /// # Errors
    ///
    /// Returns the [`TxtodoError::Parse`] of the first line that cannot be parsed.
    /// Use [`parse_lines`](Self::parse_lines) to read the other lines.
    pub fn parse_file(&self, content: &str) -> Result<Vec<Task>, TxtodoError> {
        let (tasks, errors) = self.parse_lines(content);
        match errors.into_iter().next() {
            Some(error) => Err(error),
            None => Ok(tasks),
        }
    }

    /// Parses the full contents of a todo.txt file and keeps every task that can be read.
    ///
    /// Works like [`parse_file`](Self::parse_file), but an unreadable line does not discard the others.
    /// Each one is returned as a [`TxtodoError::Parse`] with its line number, in file order.
    ///
    /// Tasks below an unreadable line never become subtasks of a task above it with the same or a deeper indentation.
    ///
    /// # Examples
    ///
    /// ```
    /// # use txtodo::*;
    /// let (tasks, errors) = TodoTxtParser::new().parse_lines("Water\n2026-02-31 Trip\nCall Ana");
    /// assert_eq!(tasks.len(), 2);
    /// assert_eq!(tasks[1].line_number, Some(3));
    /// assert!(matches!(errors[0], TxtodoError::Parse { line_number: Some(2), .. }));
    /// ```
    #[must_use]
    pub fn parse_lines(&self, content: &str) -> (Vec<Task>, Vec<TxtodoError>) {
        let mut roots = Vec::new();
        let mut errors = Vec::new();
        // The tasks that contain the current line, outermost first.
        let mut open: Vec<Task> = Vec::new();
        for (idx, line) in content.split('\n').enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let indent = get_indent_level(line);
            while open
                .last()
                .is_some_and(|task| !self.handle_subtasks || task.indent_level >= indent)
            {
                close_last(&mut open, &mut roots);
            }
            match self.parse_line_with_parent(line, open.last()) {
                Ok(mut task) => {
                    task.line_number = Some(idx + 1);
                    open.push(task);
                }
                Err(e) => errors.push(TxtodoError::Parse {
                    message: format!("Failed to parse line {}: {}", idx + 1, e),
                    line: Some(line.to_string()),
                    line_number: Some(idx + 1),
                }),
            }
        }
        while !open.is_empty() {
            close_last(&mut open, &mut roots);
        }
        relink_parents(&mut roots);
        (roots, errors)
    }

    /// Parses a single todo.txt line into a [`Task`].
    ///
    /// Takes into account the parser's [`ExtensionHandler`] and
    /// allows specifying a `parent` task so that extension inheritance and
    /// project/context inheritance are applied.
    ///
    /// # Examples
    ///
    /// ```
    /// # use txtodo::*;
    /// # fn main() -> Result<(), TxtodoError> {
    /// let parser = TodoTxtParser::new();
    /// let task = parser.parse_line_with_parent("(A) Buy milk +shopping", None)?;
    /// assert_eq!(task.priority, Some(Priority('A')));
    /// # Ok(())
    /// # }
    /// ```
    pub fn parse_line_with_parent(
        &self,
        line: &str,
        parent: Option<&Task>,
    ) -> Result<Task, TxtodoError> {
        let indent_level = get_indent_level(line);
        let trimmed = line.trim();
        let mut task = Task {
            raw: line.to_string(),
            line_number: None,
            completed: false,
            priority: None,
            creation_date: None,
            completion_date: None,
            description: String::new(),
            projects: Vec::new(),
            contexts: Vec::new(),
            extensions: IndexMap::new(),
            subtasks: Vec::new(),
            indent_level,
            parent: None,
        };

        if trimmed.starts_with("x ") {
            task.completed = true;
            parse_completed_task(trimmed, &mut task)?;
        } else {
            parse_incomplete_task(trimmed, &mut task)?;
        }

        let (projects, contexts) = extract_projects_and_contexts(&task.description);
        task.projects = projects;
        task.contexts = contexts;

        task.extensions = self.handler.parse_extensions(&task.description, parent)?;

        if let Some(p) = parent {
            inherit_parent_properties(&mut task, p);
        }

        Ok(task)
    }

    /// Parses a single todo.txt line into a [`Task`].
    ///
    /// Equivalent to [`parse_line_with_parent`](TodoTxtParser::parse_line_with_parent)
    /// with `parent` set to `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use txtodo::*;
    /// # fn main() -> Result<(), TxtodoError> {
    /// let parser = TodoTxtParser::new();
    /// let task = parser.parse_line("(A) Buy milk +shopping")?;
    /// assert_eq!(task.priority, Some(Priority('A')));
    /// # Ok(())
    /// # }
    /// ```
    pub fn parse_line(&self, line: &str) -> Result<Task, TxtodoError> {
        self.parse_line_with_parent(line, None)
    }
}

/// Moves the innermost open task into its parent, or into `roots`.
fn close_last(open: &mut Vec<Task>, roots: &mut Vec<Task>) {
    if let Some(task) = open.pop() {
        match open.last_mut() {
            Some(parent) => parent.subtasks.push(task),
            None => roots.push(task),
        }
    }
}

fn get_indent_level(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).count()
}

fn is_priority_token(token: &str) -> bool {
    if token.len() != 3 {
        return false;
    }
    let bytes = token.as_bytes();
    bytes[0] == b'(' && bytes[2] == b')' && bytes[1].is_ascii_uppercase()
}

fn parse_completed_task(line: &str, task: &mut Task) -> Result<(), TxtodoError> {
    let parts: Vec<&str> = line.split(' ').collect();
    let mut remaining: Vec<&str> = parts.into_iter().skip(1).collect();

    if let Some(&first) = remaining.first()
        && date_utils::is_date(first)
    {
        task.completion_date = Some(date_utils::parse_date(first)?);
        remaining.remove(0);
    }

    if let Some(&first) = remaining.first()
        && is_priority_token(first)
    {
        task.priority = Some(Priority::from_token(first)?);
        remaining.remove(0);
    }

    if let Some(&first) = remaining.first()
        && date_utils::is_date(first)
    {
        task.creation_date = Some(date_utils::parse_date(first)?);
        remaining.remove(0);
    }

    task.description = remaining.join(" ");
    Ok(())
}

fn parse_incomplete_task(line: &str, task: &mut Task) -> Result<(), TxtodoError> {
    let parts: Vec<&str> = line.split(' ').collect();
    let mut remaining: Vec<&str> = parts.into_iter().collect();

    if let Some(&first) = remaining.first()
        && is_priority_token(first)
    {
        task.priority = Some(Priority::from_token(first)?);
        remaining.remove(0);
    }

    if let Some(&first) = remaining.first()
        && date_utils::is_date(first)
    {
        task.creation_date = Some(date_utils::parse_date(first)?);
        remaining.remove(0);
    }

    task.description = remaining.join(" ");
    Ok(())
}

fn extract_projects_and_contexts(description: &str) -> (Vec<String>, Vec<String>) {
    let mut projects = Vec::new();
    let mut contexts = Vec::new();
    for word in description.split_whitespace() {
        let (tags, name) = if let Some(name) = word.strip_prefix('+') {
            (&mut projects, name)
        } else if let Some(name) = word.strip_prefix('@') {
            (&mut contexts, name)
        } else {
            continue;
        };
        if !name.is_empty() && !tags.iter().any(|tag| tag == name) {
            tags.push(name.to_string());
        }
    }
    (projects, contexts)
}

fn inherit_parent_properties(task: &mut Task, parent: &Task) {
    if task.projects.is_empty() && !parent.projects.is_empty() {
        task.projects = parent.projects.clone();
    }
    if task.contexts.is_empty() && !parent.contexts.is_empty() {
        task.contexts = parent.contexts.clone();
    }
}

pub(crate) fn relink_parents(tasks: &mut [Task]) {
    for t in tasks.iter_mut() {
        relink_parents_inner(t);
    }
}

fn relink_parents_inner(task: &mut Task) {
    let raw: *mut Task = task;
    for child in task.subtasks.iter_mut() {
        child.parent = NonNull::new(raw);
        relink_parents_inner(child);
    }
}
