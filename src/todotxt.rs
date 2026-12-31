use crate::error::TxtodoError;
use crate::extension::ExtensionHandler;
use crate::options::TodoOptions;
use crate::parser::{TodoTxtParser, relink_parents};
use crate::serializer::{TodoTxtSerializer, indentation};
use crate::task::Task;
use crate::task::TaskPatch;
use std::fs;

/// Input accepted by [`TodoTxt::add`] and related methods.
///
/// This enum allows callers to pass either a raw todo.txt line (as `&str` or `String`) or a pre-parsed [`Task`].
/// Conversion from `&str` and `String` is provided via [`From`] impls so callers can write:
///
/// ```
/// use txtodo::*;
/// let options = TodoOptions::default();
/// let mut todo = TodoTxt::new(options)?;
/// todo.add("(A) Buy milk @home")?;      // from &str
/// # Ok::<(), TxtodoError>(())
/// ```
#[allow(clippy::large_enum_variant)] // Boxing the task would change the public API.
pub enum TaskInput {
    /// A raw todo.txt line that still needs to be parsed.
    Line(String),
    /// An already-parsed [`Task`] that can be added directly.
    Task(Task),
}

/// Converts a `&str` into [`TaskInput::Line`].
impl From<&str> for TaskInput {
    fn from(s: &str) -> Self {
        TaskInput::Line(s.to_string())
    }
}

/// Converts a `String` into [`TaskInput::Line`].
impl From<String> for TaskInput {
    fn from(s: String) -> Self {
        TaskInput::Line(s)
    }
}

/// Converts a [`Task`] into [`TaskInput::Task`].
impl From<Task> for TaskInput {
    fn from(t: Task) -> Self {
        TaskInput::Task(t)
    }
}

/// The main entry point for managing todo.txt tasks.
///
/// `TodoTxt` holds a parsed task list and provides methods to load, save, query, add, update, and remove tasks.
/// When [`TodoOptions::auto_save`] is enabled, every mutating operation persists changes to disk automatically.
///
/// # Examples
///
/// ```no_run
/// use txtodo::*;
///
/// fn main() -> Result<(), TxtodoError> {
///     let options = TodoOptions {
///         file_path: Some("todo.txt".into()),
///         ..Default::default()
///     };
///     let mut todo = TodoTxt::new(options)?;
///     todo.load(None)?;
///     todo.add("(A) Write docs @work")?;
///     let tasks = todo.list();
///     println!("{} tasks loaded", tasks.len());
///     Ok(())
/// }
/// ```
pub struct TodoTxt {
    /// The current list of top-level tasks. Subtasks are nested inside each [`Task`].
    pub tasks: Vec<Task>,
    pub(crate) file_path: Option<String>,
    pub(crate) auto_save: bool,
    pub(crate) handle_subtasks: bool,
    pub(crate) parser: TodoTxtParser,
    pub(crate) serializer: TodoTxtSerializer,
    pub(crate) handler: ExtensionHandler,
    errors: Vec<TxtodoError>,
    layout: Layout,
}

/// What the text holds besides its tasks, so that saving keeps it.
#[derive(Default)]
struct Layout {
    /// Blank and unreadable lines, with their 1-based numbers.
    other_lines: Vec<(usize, String)>,
    /// How many lines were loaded with a line ending.
    terminated: usize,
    /// The number for the next task added at the end.
    next_line: usize,
    /// The number of the last loaded line, if it had no line ending.
    open_line: Option<usize>,
    /// Whether new lines end with CRLF.
    crlf: bool,
}

impl std::fmt::Debug for TodoTxt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TodoTxt")
            .field("tasks", &self.tasks.len())
            .field("file_path", &self.file_path)
            .field("auto_save", &self.auto_save)
            .field("handle_subtasks", &self.handle_subtasks)
            .finish()
    }
}

impl TodoTxt {
    /// Creates a new `TodoTxt` instance from the given [`TodoOptions`].
    ///
    /// The returned instance has an empty task list.
    /// Call [`load`](Self::load) to populate it from a file.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if the configured extensions fail to initialise.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let todo = TodoTxt::new(options)?;
    /// assert!(todo.list().is_empty());
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn new(options: TodoOptions) -> Result<Self, TxtodoError> {
        let handle_subtasks = options.handle_subtasks;
        let handler = ExtensionHandler::with_extensions(options.extensions.clone())?;
        let parser = TodoTxtParser::with_options(handler.clone(), handle_subtasks);
        let serializer = TodoTxtSerializer::with_handler(handler.clone());

        let file_path = options.file_path.clone();

        Ok(Self {
            tasks: Vec::new(),
            file_path,
            auto_save: options.auto_save,
            handle_subtasks,
            parser,
            serializer,
            handler,
            errors: Vec::new(),
            layout: Layout {
                next_line: 1,
                ..Default::default()
            },
        })
    }

    /// Loads tasks from a todo.txt file.
    ///
    /// If `file_path` is `Some`, that path is used;
    /// otherwise the path configured at construction time is used.
    /// When no path is available an error is returned.
    ///
    /// An unreadable line is not a failure: it is reported by [`errors`](Self::errors) and kept when saving.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if the file cannot be read.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use txtodo::*;
    /// let options = TodoOptions {
    ///     file_path: Some("todo.txt".into()),
    ///     ..Default::default()
    /// };
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.load(None)?;
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn load(&mut self, file_path: Option<&str>) -> Result<(), TxtodoError> {
        let path_str = resolve_path(self.file_path.as_deref(), file_path)?;
        let content = fs::read_to_string(&path_str)?;
        self.load_str(&content);
        if self.file_path.is_none() {
            self.file_path = Some(path_str);
        }
        Ok(())
    }

    /// Reads tasks from the text of a todo.txt file, in place of the current ones.
    ///
    /// Unreadable lines are reported by [`errors`](Self::errors).
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let mut todo = TodoTxt::new(TodoOptions::default())?;
    /// todo.load_str("Water\r\n\r\n2026-02-31 Trip\r\n\tCall  Ana\r\n");
    /// assert_eq!(todo.list().len(), 2);
    /// assert_eq!(todo.errors().len(), 1);
    ///
    /// todo.remove([0])?;
    /// assert_eq!(todo.to_text()?, "\r\n2026-02-31 Trip\r\n\tCall  Ana\r\n");
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn load_str(&mut self, content: &str) {
        (self.tasks, self.errors) = self.parser.parse_lines(content);
        let terminated = content.matches('\n').count();
        let open_line = (!content.is_empty() && !content.ends_with('\n')).then_some(terminated + 1);
        let list = self.list();
        let mut tasks = list.iter().filter_map(|t| t.line_number).peekable();
        let other_lines = content
            .split_terminator('\n')
            .enumerate()
            .filter(|(idx, _)| tasks.next_if_eq(&(idx + 1)).is_none())
            .map(|(idx, line)| (idx + 1, line.to_string()))
            .collect();
        self.layout = Layout {
            other_lines,
            terminated,
            next_line: open_line.unwrap_or(terminated) + 1,
            open_line,
            crlf: content.contains("\r\n"),
        };
    }

    /// Returns one [`TxtodoError::Parse`] per line that could not be read by the last load.
    ///
    /// These lines are not tasks, but [`save`](Self::save) keeps them.
    #[must_use]
    pub fn errors(&self) -> &[TxtodoError] {
        &self.errors
    }

    /// Returns the text that [`save`](Self::save) writes.
    ///
    /// Only the lines of changed tasks differ from the text that was loaded.
    /// Blank lines, unreadable lines, indentation and line endings are kept.
    ///
    /// Extensions with a custom serializer, or with [`shadow`](crate::TodoTxtExtension::shadow) set to `false`, are always written again.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if a task cannot be serialized.
    pub fn to_text(&self) -> Result<String, TxtodoError> {
        Ok(self.join(&self.lines()?.0))
    }

    /// Returns every line of the text with its ending, and the position of each task among them.
    fn lines(&self) -> Result<(Vec<String>, Vec<usize>), TxtodoError> {
        let mut lines = Vec::new();
        let mut positions = Vec::new();
        let mut others = self.layout.other_lines.iter().peekable();
        for task in self.list() {
            while let Some((number, line)) =
                others.next_if(|(other, _)| task.line_number.is_some_and(|n| *other < n))
            {
                lines.push(self.end_line(Some(*number), line.clone()));
            }
            positions.push(lines.len());
            let line = self.serializer.serialize_line(task)?;
            lines.push(self.end_line(task.line_number, line));
        }
        for (number, line) in others {
            lines.push(self.end_line(Some(*number), line.clone()));
        }
        Ok((lines, positions))
    }

    fn end_line(&self, number: Option<usize>, line: String) -> String {
        match number {
            Some(n) if n <= self.layout.terminated => line + "\n",
            Some(_) if number == self.layout.open_line => line,
            _ => self.new_line(&line),
        }
    }

    /// Ends a line that was not loaded. A task from a CRLF file still has its `\r`.
    fn new_line(&self, line: &str) -> String {
        line.trim_end_matches('\r').to_string() + self.line_ending()
    }

    fn line_ending(&self) -> &'static str {
        if self.layout.crlf { "\r\n" } else { "\n" }
    }

    /// Joins lines. Only the last one may have no ending.
    fn join(&self, lines: &[String]) -> String {
        let mut text = String::new();
        for line in lines {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push_str(self.line_ending());
            }
            text.push_str(line);
        }
        text
    }

    /// Inserts lines at a position given by [`lines`](Self::lines), then reads the whole text again.
    ///
    /// This finds the parent of every line. It is safe because [`sort`](Self::sort) and [`add`](Self::add) keep a text that reads as the same tree.
    fn insert_lines(&mut self, mut lines: Vec<String>, position: usize, new_lines: Vec<String>) {
        let open_end = lines.last().is_some_and(|line| !line.ends_with('\n'));
        let mut new_lines: Vec<_> = new_lines.iter().map(|line| self.new_line(line)).collect();
        if open_end
            && position == lines.len()
            && let Some(last) = new_lines.last_mut()
        {
            last.truncate(last.len() - self.line_ending().len());
        }
        lines.splice(position..position, new_lines);
        self.load_str(&self.join(&lines));
    }

    /// Saves the current task list to a todo.txt file.
    ///
    /// If `file_path` is `Some`, that path is used;
    /// otherwise the path configured at construction time is used.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if no file path is available,
    /// the tasks cannot be serialised, or the file cannot be written.
    ///
    /// See [`to_text`](Self::to_text) for what is kept from the loaded file.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use txtodo::*;
    /// let options = TodoOptions {
    ///     file_path: Some("todo.txt".into()),
    ///     ..Default::default()
    /// };
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.load(None)?;
    /// todo.save(None)?;
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn save(&self, file_path: Option<&str>) -> Result<(), TxtodoError> {
        let path_str = resolve_path(self.file_path.as_deref(), file_path)?;
        let content = self.to_text()?;
        fs::write(&path_str, content)?;
        Ok(())
    }

    /// Enables or disables automatic saving after every mutation.
    ///
    /// When enabled, any method that modifies the task list will automatically call [`save`](Self::save) if a file path is configured.
    pub fn set_auto_save(&mut self, on: bool) {
        self.auto_save = on;
    }

    /// Returns a shared reference to the [`ExtensionHandler`].
    #[must_use]
    pub fn extension_handler(&self) -> &ExtensionHandler {
        &self.handler
    }

    /// Returns a mutable reference to the [`ExtensionHandler`].
    #[must_use]
    pub fn extension_handler_mut(&mut self) -> &mut ExtensionHandler {
        &mut self.handler
    }

    /// Returns all tasks (including subtasks) as a flat list.
    ///
    /// The list is in pre-order depth-first order: a parent appears before its subtasks.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("Buy groceries")?;
    /// assert_eq!(todo.list().len(), 1);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    #[must_use]
    pub fn list(&self) -> Vec<&Task> {
        self.list_filtered(None, None)
    }

    /// Returns all tasks as a flat list, optionally filtered and sorted.
    ///
    /// When `filter` is `Some`, only tasks matching the predicate are included.
    /// When `sorter` is `Some`, the resulting list is sorted according to the comparator.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// use std::rc::Rc;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("(A) Urgent task")?;
    /// todo.add("(B) Low priority")?;
    /// let filter: TaskFilter = Rc::new(|t: &Task| t.priority == Some(Priority('A')));
    /// let high: Vec<&Task> = todo.list_filtered(Some(&filter), None);
    /// assert_eq!(high.len(), 1);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    #[must_use]
    pub fn list_filtered(
        &self,
        filter: Option<&crate::TaskFilter>,
        sorter: Option<&crate::TaskSorter>,
    ) -> Vec<&Task> {
        let mut flat: Vec<&Task> = Vec::new();
        for t in &self.tasks {
            flatten_into(&mut flat, t);
        }
        if let Some(f) = filter {
            flat.retain(|t| f(t));
        }
        if let Some(s) = sorter {
            flat.sort_by(|a, b| s(a, b));
        }
        flat
    }

    /// Returns a clone of the task tree, keeping only tasks that match the filter.
    /// Subtasks of a matching parent are preserved.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// use std::rc::Rc;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("(A) Important")?;
    /// todo.add("(B) Normal")?;
    /// let filter: TaskFilter = Rc::new(|t: &Task| t.priority == Some(Priority('A')));
    /// let filtered = todo.filter(&filter);
    /// assert_eq!(filtered.len(), 1);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    #[must_use]
    pub fn filter(&self, filter: &crate::TaskFilter) -> Vec<Task> {
        let mut out = Vec::new();
        for t in &self.tasks {
            if let Some(clone) = filter_tree(t, filter) {
                out.push(clone);
            }
        }
        out
    }

    /// Sorts tasks in-place using the given comparator.
    ///
    /// Sorting is applied recursively: each level of the task tree is sorted independently.
    /// A task that is indented deeper than the sibling now above it takes the indentation of that sibling,
    /// because the text would make it a subtask.
    pub fn sort(&mut self, sorter: &crate::TaskSorter) {
        sort_recursive(&mut self.tasks, sorter);
        if self.handle_subtasks {
            align_siblings(&mut self.tasks);
        }
    }

    /// Adds a single task to the list.
    ///
    /// Accepts anything that implements `Into<TaskInput>`, including `&str`, `String`, and [`Task`].
    /// If subtask handling is enabled, the task is inserted into the tree at the correct position
    /// based on its indent level.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if the input cannot be parsed or auto-save is
    /// enabled and the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("(A) Buy milk @home")?;
    /// assert_eq!(todo.list().len(), 1);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn add(&mut self, input: impl Into<TaskInput>) -> Result<(), TxtodoError> {
        let input = input.into();
        let task = match input {
            TaskInput::Line(s) => self.parser.parse_line(&s)?,
            TaskInput::Task(t) => t,
        };
        self.append(vec![task])?;
        self.save_if_needed()
    }

    /// Adds multiple tasks to the list in a single operation.
    ///
    /// Each item in the iterator can be a `&str`, `String`, or [`Task`].
    /// When subtask handling is enabled, the entire batch is parsed and
    /// inserted into the tree atomically.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if any input cannot be parsed
    /// or auto-save is enabled and the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add_many(["Task 1", "Task 2", "Task 3"])?;
    /// assert_eq!(todo.list().len(), 3);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn add_many(
        &mut self,
        inputs: impl IntoIterator<Item = impl Into<TaskInput>>,
    ) -> Result<(), TxtodoError> {
        let mut tasks: Vec<Task> = Vec::new();
        for input in inputs {
            let input = input.into();
            let task = match input {
                TaskInput::Line(s) => self.parser.parse_line(&s)?,
                TaskInput::Task(t) => t,
            };
            tasks.push(task);
        }
        self.append(tasks)?;
        self.save_if_needed()
    }

    /// Inserts a task at the given position in the flat task list.
    ///
    /// Negative indices count from the end of the list (e.g., `-1` is the last position).
    /// If the index is beyond the end, the task is appended.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if the input cannot be parsed
    /// or auto-save is enabled and the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("First")?;
    /// todo.add("Third")?;
    /// todo.insert(1, "Second")?;
    /// let descs: Vec<&str> = todo.list().iter().map(|t| t.description.as_str()).collect();
    /// assert_eq!(descs, vec!["First", "Second", "Third"]);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn insert(&mut self, index: i64, input: impl Into<TaskInput>) -> Result<(), TxtodoError> {
        let input = input.into();
        let task = match input {
            TaskInput::Line(s) => self.parser.parse_line(&s)?,
            TaskInput::Task(t) => t,
        };

        let flat_len = self.flat_len() as i64;
        let mut resolved = if index < 0 { flat_len + index } else { index };
        if resolved < 0 {
            resolved = 0;
        }

        let at_end = resolved >= flat_len || (index == -(flat_len) && task.indent_level == 0);

        if at_end {
            return self.add(task);
        }

        let (lines, positions) = self.lines()?;
        let new_lines = self.serializer.serialize_task(&task)?;
        self.insert_lines(lines, positions[resolved as usize], new_lines);
        self.save_if_needed()
    }

    /// Adds a task as the first subtask of the task at the given index.
    ///
    /// Negative indices count from the end (e.g., `-1` is the last task).
    /// The new line uses the indentation of the existing subtasks, so that they stay its siblings.
    /// Without any, it is indented below its parent by the spaces in front of `line`, or by four spaces.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if the index is out of bounds, the line cannot be parsed or is not a single line,
    /// or auto-save is enabled and the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let mut todo = TodoTxt::new(TodoOptions::default())?;
    /// todo.load_str("Trip +Paris\n  Pack\nCall Ana\n");
    /// todo.add_subtask(0, "Book a room")?;
    /// assert_eq!(todo.to_text()?, "Trip +Paris\n  Book a room\n  Pack\nCall Ana\n");
    /// assert_eq!(todo.list()[1].projects, ["Paris"]);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn add_subtask(&mut self, index: i64, line: &str) -> Result<(), TxtodoError> {
        let list = self.list();
        let idx = resolve_index(index, list.len())?;
        let parent = list[idx];
        let text = line.trim();
        let indent = match (
            parent.subtasks.first(),
            line.len() - line.trim_start().len(),
        ) {
            (Some(sibling), _) => indentation(sibling),
            (None, 0) => indentation(parent) + "    ",
            (None, own) => indentation(parent) + &line[..own],
        };
        let task = self.parser.parse_line(text)?;
        check_reads_back(&task, text, &self.parser)?;

        let (lines, positions) = self.lines()?;
        self.insert_lines(lines, positions[idx] + 1, vec![indent + text]);
        self.save_if_needed()
    }

    /// Marks tasks as completed by their 1-based indices.
    ///
    /// Negative indices count from the end (e.g., `-1` is the last task).
    /// Duplicate indices are silently ignored.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if any index is out of bounds
    /// or auto-save is enabled and the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("Buy groceries")?;
    /// todo.mark([0_i64])?;
    /// assert!(todo.list()[0].completed);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn mark(&mut self, numbers: impl IntoIterator<Item = i64>) -> Result<(), TxtodoError> {
        let nums: Vec<i64> = numbers.into_iter().collect();
        let flat_len = self.list().len();
        let mut indices: Vec<usize> = Vec::new();
        for n in &nums {
            indices.push(resolve_index(*n, flat_len)?);
        }
        indices.sort_unstable();
        indices.dedup();
        for &idx in &indices {
            if let Some(t) = Self::nth_flat_mut(&mut self.tasks, idx) {
                t.completed = true;
                if t.completion_date.is_none() {
                    t.completion_date = Some(time::OffsetDateTime::now_utc().date());
                }
            }
        }
        self.save_if_needed()
    }

    /// Unmarks tasks (sets them as not completed) by their indices.
    ///
    /// Negative indices count from the end (e.g., `-1` is the last task).
    /// Duplicate indices are silently ignored.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if any index is out of bounds
    /// or auto-save is enabled and the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("Buy groceries")?;
    /// todo.mark([0_i64])?;
    /// assert!(todo.list()[0].completed);
    /// todo.unmark([0_i64])?;
    /// assert!(!todo.list()[0].completed);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn unmark(&mut self, numbers: impl IntoIterator<Item = i64>) -> Result<(), TxtodoError> {
        let nums: Vec<i64> = numbers.into_iter().collect();
        let flat_len = self.list().len();
        let mut indices: Vec<usize> = Vec::new();
        for n in &nums {
            indices.push(resolve_index(*n, flat_len)?);
        }
        indices.sort_unstable();
        indices.dedup();
        for &idx in &indices {
            if let Some(t) = Self::nth_flat_mut(&mut self.tasks, idx) {
                t.completed = false;
                t.completion_date = None;
            }
        }
        self.save_if_needed()
    }

    /// Removes tasks by their indices.
    ///
    /// Negative indices count from the end (e.g., `-1` is the last task).
    /// Duplicate indices are silently ignored.
    /// Removal proceeds in reverse order so that earlier indices remain valid.
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if any index is out of bounds
    /// or auto-save is enabled and the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("Task 1")?;
    /// todo.add("Task 2")?;
    /// todo.remove([1_i64])?;
    /// assert_eq!(todo.list().len(), 1);
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn remove(&mut self, numbers: impl IntoIterator<Item = i64>) -> Result<(), TxtodoError> {
        let nums: Vec<i64> = numbers.into_iter().collect();
        let flat_len = self.list().len();
        let mut indices: Vec<usize> = Vec::new();
        for n in &nums {
            indices.push(resolve_index(*n, flat_len)?);
        }
        indices.sort_unstable();
        indices.dedup();
        // Remove in reverse so earlier indices remain valid.
        for &idx in indices.iter().rev() {
            remove_nth_flat(&mut self.tasks, idx);
        }
        self.save_if_needed()
    }

    /// Updates a single task at the given index using a [`TaskPatch`].
    ///
    /// Negative indices count from the end (e.g., `-1` is the last task).
    /// Only the fields present in the patch are modified.
    /// A new description is read again for its projects, contexts and extensions, and for what its subtasks inherit.
    ///
    /// # Errors
    ///
    /// An error changes nothing, except that a failed auto-save keeps the change in memory.
    ///
    /// Returns [`TxtodoError::Validation`] if the new line would be read as something else.
    /// For example, `x (A) 2026-01-01 Trip` without its priority reads as completed on 2026-01-01.
    /// To complete a task that has a creation date, also set `completion_date` or use [`mark`](Self::mark).
    /// Returns [`TxtodoError`] if the index is out of bounds
    /// or auto-save is enabled and the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("(A) Buy milk")?;
    /// let patch = TaskPatch {
    ///     priority: Some(Some(Priority('B'))),
    ///     ..Default::default()
    /// };
    /// todo.update(0, patch)?;
    /// assert_eq!(todo.list()[0].priority, Some(Priority('B')));
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn update(&mut self, index: i64, patch: TaskPatch) -> Result<(), TxtodoError> {
        let list = self.list();
        let idx = resolve_index(index, list.len())?;
        let task = list[idx];
        let mut updated = task.clone();
        // The extensions of the old description do not apply to the new one.
        if let Some(description) = &patch.description {
            updated.extensions = self.parser.handler().parse_extensions(description, None)?;
        }
        let new_description = patch.description.is_some();
        patch.apply(&mut updated);
        check_reads_back(
            &updated,
            &self.serializer.serialize_line(&updated)?,
            &self.parser,
        )?;
        if new_description {
            let is_parent = |t: &&&Task| t.subtasks.iter().any(|sub| std::ptr::eq(sub, task));
            let parent = list[..idx].iter().rev().find(is_parent);
            updated = self.read_again(&updated, parent.copied())?;
        }
        if let Some(task) = Self::nth_flat_mut(&mut self.tasks, idx) {
            *task = updated;
            relink_parents(std::slice::from_mut(task));
        }
        self.save_if_needed()
    }

    /// Reads the line of a task again, with what it inherits, and then its subtasks.
    fn read_again(&self, task: &Task, parent: Option<&Task>) -> Result<Task, TxtodoError> {
        let line = self.serializer.serialize_line(task)?;
        let mut read = self.parser.parse_line_with_parent(&line, parent)?;
        read.line_number = task.line_number;
        read.parent = task.parent;
        let subtasks = task.subtasks.iter();
        read.subtasks = subtasks
            .map(|subtask| self.read_again(subtask, Some(&read)))
            .collect::<Result<_, _>>()?;
        Ok(read)
    }

    /// Updates multiple tasks in a single operation.
    ///
    /// Each item in the iterator is a `(index, patch)` pair.
    /// Negative indices count from the end (e.g., `-1` is the last task).
    ///
    /// # Errors
    ///
    /// Returns [`TxtodoError`] if any index is out of bounds, the patch cannot be applied,
    /// or auto-save is enabled and the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use txtodo::*;
    /// let options = TodoOptions::default();
    /// let mut todo = TodoTxt::new(options)?;
    /// todo.add("Task 1")?;
    /// todo.add("Task 2")?;
    /// let updates = vec![
    ///     (0, TaskPatch { priority: Some(Some(Priority('A'))), ..Default::default() }),
    ///     (1, TaskPatch { priority: Some(Some(Priority('B'))), ..Default::default() }),
    /// ];
    /// todo.update_many(updates)?;
    /// # Ok::<(), TxtodoError>(())
    /// ```
    pub fn update_many(
        &mut self,
        updates: impl IntoIterator<Item = (i64, TaskPatch)>,
    ) -> Result<(), TxtodoError> {
        for (idx, patch) in updates {
            self.update(idx, patch)?;
        }
        Ok(())
    }

    /// Adds tasks after the last line.
    fn append(&mut self, mut tasks: Vec<Task>) -> Result<(), TxtodoError> {
        let has_subtasks = tasks.iter().any(|task| task.indent_level > 0);
        if self.handle_subtasks && has_subtasks && !self.errors.is_empty() {
            // An unreadable line can separate a new subtask from the tasks above, so read the text.
            let (mut lines, _) = self.lines()?;
            for task in &tasks {
                let new_lines = self.serializer.serialize_task(task)?;
                lines.extend(new_lines.iter().map(|line| self.new_line(line)));
            }
            self.load_str(&self.join(&lines));
            return Ok(());
        }
        for task in &mut tasks {
            number_lines(task, &mut self.layout.next_line);
        }
        if self.handle_subtasks {
            return self.add_tasks_batch(tasks, true);
        }
        self.tasks.append(&mut tasks);
        Ok(())
    }

    fn add_tasks_batch(&mut self, tasks: Vec<Task>, _is_first: bool) -> Result<(), TxtodoError> {
        for task in tasks {
            if task.indent_level == 0 {
                self.tasks.push(task);
            } else {
                if let Some(p_idx) = find_parent_in_flat(&self.tasks, task.indent_level) {
                    let mut task = task;
                    let parent: *mut Task = &mut self.tasks[p_idx];
                    unsafe {
                        task.parent = Some(std::ptr::NonNull::new_unchecked(parent));
                    }
                    unsafe {
                        (*parent).subtasks.push(task);
                    }
                } else {
                    self.tasks.push(task);
                }
            }
        }
        Ok(())
    }

    fn flat_len(&self) -> usize {
        self.list().len()
    }

    fn save_if_needed(&self) -> Result<(), TxtodoError> {
        if self.auto_save
            && let Some(ref path) = self.file_path
        {
            self.save(Some(path))?;
        }
        Ok(())
    }

    /// Walk the tree depth-first (pre-order) and return the n-th task as a
    /// mutable reference, or `None` if `target` is out of bounds.
    fn nth_flat_mut(tasks: &mut [Task], target: usize) -> Option<&mut Task> {
        let mut counter = 0usize;
        nth_flat_mut_inner(tasks, target, &mut counter)
    }
}

/// Checks that `line` is a single line that the parser reads as `task`.
fn check_reads_back(task: &Task, line: &str, parser: &TodoTxtParser) -> Result<(), TxtodoError> {
    let read = parser.parse_line(line)?;
    let fields = |t: &Task| {
        (
            t.indent_level,
            t.completed,
            t.priority,
            t.creation_date,
            // An open task has no completion date in its line.
            t.completion_date.filter(|_| t.completed),
        )
    };
    if line.trim().is_empty() || line.contains('\n') || fields(&read) != fields(task) {
        return Err(TxtodoError::Validation {
            message: format!("The line would be read as another task: {line}"),
            field: None,
        });
    }
    Ok(())
}

fn resolve_path(current: Option<&str>, given: Option<&str>) -> Result<String, TxtodoError> {
    if let Some(p) = given {
        return Ok(p.to_string());
    }
    if let Some(p) = current {
        return Ok(p.to_string());
    }
    Err(TxtodoError::Generic("No file path specified".to_string()))
}

/// Converts a signed index into a valid `usize` within the given range.
///
/// Negative values wrap from the end (`-1` = last element)
/// and are validated against `len`.
/// `0` and `-0` are treated specially: when `len` is `0` they succeed (wrapping to `0`),
/// otherwise `-0` times out as out of bounds.
///
/// # Errors
///
/// Returns [`TxtodoError::Generic`] if the resolved index does not
/// fall within the range for `len`.
///
/// # Examples
///
/// ```
/// # use txtodo::resolve_index;
/// assert_eq!(resolve_index(2, 5).unwrap(), 2);
/// assert_eq!(resolve_index(-1, 5).unwrap(), 4);
/// assert_eq!(resolve_index(-5, 5).unwrap(), 0);
/// assert!(resolve_index(5, 5).is_err());
/// ```
pub fn resolve_index(original: i64, len: usize) -> Result<usize, TxtodoError> {
    if original < 0 {
        let wrapped = (len as i64) + original;
        if wrapped < 0 || wrapped >= len as i64 {
            return Err(out_of_bounds(original, len));
        }
        Ok(wrapped as usize)
    } else {
        if (original as usize) >= len {
            return Err(out_of_bounds(original, len));
        }
        Ok(original as usize)
    }
}

fn out_of_bounds(original: i64, len: usize) -> TxtodoError {
    let msg = if len == 0 {
        format!("Index out of bounds: {original}. Valid range is 0..-1 or -0..-1")
    } else {
        let max = len - 1;
        format!("Index out of bounds: {original}. Valid range is 0..{max} or -{len}..-1")
    };
    TxtodoError::Generic(msg)
}

fn flatten_into<'a>(out: &mut Vec<&'a Task>, task: &'a Task) {
    out.push(task);
    for c in &task.subtasks {
        flatten_into(out, c);
    }
}

fn filter_tree(task: &Task, filter: &crate::TaskFilter) -> Option<Task> {
    if !filter(task) {
        return None;
    }
    let mut clone = task.clone();
    clone.subtasks = Vec::new();
    for sub in &task.subtasks {
        if let Some(c) = filter_tree(sub, filter) {
            clone.subtasks.push(c);
        }
    }
    Some(clone)
}

fn sort_recursive(tasks: &mut [Task], sorter: &crate::TaskSorter) {
    for t in tasks.iter_mut() {
        sort_recursive(&mut t.subtasks, sorter);
    }
    tasks.sort_by(|a, b| sorter(a, b));
}

fn align_siblings(tasks: &mut [Task]) {
    let mut above = usize::MAX;
    for task in tasks {
        above = above.min(task.indent_level);
        task.indent_level = above;
        align_siblings(&mut task.subtasks);
    }
}

/// Gives the next line numbers to a new task and its subtasks.
fn number_lines(task: &mut Task, next_line: &mut usize) {
    task.line_number = Some(*next_line);
    *next_line += 1;
    for subtask in &mut task.subtasks {
        number_lines(subtask, next_line);
    }
}

fn find_parent_in_flat(tasks: &[Task], indent: usize) -> Option<usize> {
    (0..tasks.len())
        .rev()
        .find(|&i| tasks[i].indent_level < indent)
}

fn nth_flat_mut_inner<'a>(
    tasks: &'a mut [Task],
    target: usize,
    counter: &mut usize,
) -> Option<&'a mut Task> {
    for t in tasks.iter_mut() {
        if *counter == target {
            return Some(t);
        }
        *counter += 1;
        if let Some(found) = nth_flat_mut_inner(&mut t.subtasks, target, counter) {
            return Some(found);
        }
    }
    None
}

/// Remove the n-th task (pre-order) from the tree.
fn remove_nth_flat(tasks: &mut Vec<Task>, target: usize) -> bool {
    let mut counter = 0usize;
    remove_nth_flat_inner(tasks, target, &mut counter)
}

fn remove_nth_flat_inner(tasks: &mut Vec<Task>, target: usize, counter: &mut usize) -> bool {
    for i in 0..tasks.len() {
        if *counter == target {
            tasks.remove(i);
            return true;
        }
        *counter += 1;
        if remove_nth_flat_inner(&mut tasks[i].subtasks, target, counter) {
            return true;
        }
    }
    false
}
