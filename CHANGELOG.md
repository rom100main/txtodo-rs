# Changelog

All notable changes will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

- Serializing a task no longer hangs when its description starts with a symbol, an accented letter or an emoji and has an extension later (e.g. `@phone Call Mom due:2024-01-15`).
- Extension values that were not changed keep their original text (e.g. `tel:0612345678` no longer loses its leading zero).
- Changing an extension whose key appears twice replaces the last value, which is the one `extensions` holds, instead of the first.
- Projects and contexts are whole words, as in the todo.txt format: `+garage-sale` and `+été` are no longer cut, and `mom@example.com` is no longer a context.
- `TodoTxt::insert` no longer reverts the edits made since the tasks were loaded.
- Updating a description no longer writes the old extension values into the new text (`due:2026-02-01` became the old `due:2026-01-01`), and reads its projects and contexts again.

### Added

- `TodoTxtParser::parse_lines` reads every task it can, and returns one error per unreadable line.
- `Task::line_number` gives the line of a task when its file was read, or when it was added at the end.
- `TodoTxt::load_str` and `TodoTxt::to_text` work on text, without a file.
- `TodoTxt::errors` gives the lines that could not be read.
- `TodoTxt::add_subtask` adds a subtask with the indentation of its siblings.

### Changed

- `TodoTxt::load` succeeds when a line is unreadable. That line is in `errors()` and stays in the file. Before, loading failed, and saving afterwards erased the file.
- `TodoTxt::sort` removes the extra indentation of a task that would become a subtask of its sibling in the text.
- `TodoTxt::save` rewrites only the lines of changed tasks, except for extensions with a custom serializer or `shadow(false)`. It keeps blank lines, tabs, spaces and CRLF line endings, and ends a new last line with a line ending.
- `TodoTxt::update` returns an error, and changes nothing, when the new line would be read as another task (e.g. an empty line, an impossible date, or a completed task with a creation date but no completion date).

## [1.0.2] - 2026-07-09

### Fixed

- Empty lines are now skipped during parsing instead of being counted as empty tasks.

## [1.0.1] - 2026-07-02

### Fixed

- Extensions are now preserved in their original position during serialization instead of being moved to the end of the description.
