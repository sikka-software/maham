# UI lab

`ui_lab` renders the real `MahamApp` in an offscreen egui harness. There is no
window and no operating-system cursor: widgets are located through the AccessKit
tree (the same tree a screen reader uses) and clicked by name. That makes visual
review scriptable, reproducible, and safe to run while someone else is using the
computer.

The lab lives in `crates/ui-egui/examples/ui_lab.rs` and is compiled only when
the `ui-lab` feature is enabled, so it never ships in a release build.

## Running it

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace "C:\path\to\workspace" \
    --script target/ui-lab/review.txt \
    --out target/ui-lab/review
```

Without `--workspace` the lab opens the same demo data as the browser build.
Without `--script` it renders one screenshot.

| Flag | Meaning |
| --- | --- |
| `--workspace DIR` | Open a real workspace (also `MAHAM_UI_WORKSPACE`) |
| `--script FILE` | Run a step script instead of a single screenshot |
| `--out DIR` | Screenshot directory (default `target/ui-lab`) |
| `--shot FILE` | Exact path for the single screenshot |
| `--size WIDTHxHEIGHT` | Window size in points (default `1920x1080`) |
| `--scale FACTOR` | Pixels per point (default `1.0`; use `2` for crisp images) |
| `--dump` | Print the AccessKit widget tree before running the script |
| `--cursor` | Draw a marker where the last synthetic click landed |

The lab reads the installed app's preferences from
`%APPDATA%\Maham\preferences.json`, so screenshots use the same theme, accent,
and scale as the desktop app. It never writes preferences back.

### GPU backend

On this machine wgpu's DX12 backend crashes when rendering offscreen without a
window (`0xC0000005`). The lab therefore defaults to Vulkan. Override it with
the usual wgpu variable:

```sh
$env:WGPU_BACKEND = "dx12"   # or "gl"
```

## Scripts

One step per line. Blank lines and `#` comments are ignored. Arguments in double
quotes may contain `\"`, `\\`, `\n`, and `\t`.

```text
# Open a task, rename it, and verify the save toast.
click "Buy groceries"
click "Task title"
hotkey ctrl+a
type "Buy oat milk"
hotkey ctrl+s
shot renamed

# Create a task from the palette.
hotkey ctrl+k
type "new task"
key Enter
type "Plan the winter sprint"
click "Create task"
shot created
```

[`palette-commands.txt`](ui-lab/palette-commands.txt) is a checked-in scenario
for the palette's curated Commands section, filtered command results, and
running a command with Enter:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/palette-commands.txt --out target/ui-lab/palette
```

[`palette-create.txt`](ui-lab/palette-create.txt) creates a Space and a Folder
from the palette:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/palette-create-workspace \
    --script docs/ui-lab/palette-create.txt --out target/ui-lab/palette-create
```

[`palette-status.txt`](ui-lab/palette-status.txt) sets a selected task's status
and priority from the palette:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/palette-status-workspace \
    --script docs/ui-lab/palette-status.txt --out target/ui-lab/palette-status
```

[`palette-move.txt`](ui-lab/palette-move.txt) moves a selected task to another
List from the palette:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/palette-move-workspace \
    --script docs/ui-lab/palette-move.txt --out target/ui-lab/palette-move
```

[`palette-subtask.txt`](ui-lab/palette-subtask.txt) creates a subtask under the
selected task:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/palette-subtask-workspace \
    --script docs/ui-lab/palette-subtask.txt --out target/ui-lab/palette-subtask
```

[`recents.txt`](ui-lab/recents.txt) opens three Lists, pins one recent chip,
then removes another:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/recents-workspace \
    --script docs/ui-lab/recents.txt --out target/ui-lab/recents
```

[`profile-menu.txt`](ui-lab/profile-menu.txt) opens the top-bar profile menu and
switches presence to Focus mode:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/profile-menu-workspace \
    --script docs/ui-lab/profile-menu.txt --out target/ui-lab/profile-menu
```

[`palette-task-actions.txt`](ui-lab/palette-task-actions.txt) selects a demo task
first, then captures the palette's Task group, a filtered task action, and the
delete confirmation (the palette never deletes on its own):

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/palette-task-actions.txt --out target/ui-lab/task-actions
```

[`dependency-safety.txt`](ui-lab/dependency-safety.txt) opens a task with open
subtasks, unchecked checklist items, and an open dependency, captures the close
warning for one task and for a bulk selection, then drags a dated task in Gantt
to capture the dependent-reschedule prompt:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/dependency-safety-workspace \
    --script docs/ui-lab/dependency-safety.txt \
    --out target/ui-lab/dependency-safety
```

Seed that scratch workspace with one in-progress task named "Launch the website"
that has an open subtask, two unchecked checklist items, a dependency on "Write
the copy", and two dated transitive dependents. The workspace folder must exist
first.

[`docs-toolbar.txt`](ui-lab/docs-toolbar.txt) creates a Doc in a scratch
workspace, bolds a selected word through the Docs toolbar, and captures both the
plain selection and the formatted result:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-workspace \
    --script docs/ui-lab/docs-toolbar.txt --out target/ui-lab/docs-toolbar
```

[`doc-export.txt`](ui-lab/doc-export.txt) creates a page, saves body text,
captures the **Export** action, then searches for a body-only word:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/doc-export-workspace \
    --script docs/ui-lab/doc-export.txt --out target/ui-lab/doc-export
```

[`doc-backlinks.txt`](ui-lab/doc-backlinks.txt) links one page to another and
opens the target's Backlinks menu:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/doc-backlinks-workspace \
    --script docs/ui-lab/doc-backlinks.txt --out target/ui-lab/doc-backlinks
```

[`doc-mentions.txt`](ui-lab/doc-mentions.txt) mentions a page by title and opens
the Mentions menu:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/doc-mentions-workspace \
    --script docs/ui-lab/doc-mentions.txt --out target/ui-lab/doc-mentions
```

[`doc-html-export.txt`](ui-lab/doc-html-export.txt) opens the Markdown/HTML
export menu:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/doc-html-export-workspace \
    --script docs/ui-lab/doc-html-export.txt --out target/ui-lab/doc-html-export
```

[`doc-template.txt`](ui-lab/doc-template.txt) saves a page as a template and
creates a new page from it:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/doc-template-workspace \
    --script docs/ui-lab/doc-template.txt --out target/ui-lab/doc-template
```

[`doc-tags.txt`](ui-lab/doc-tags.txt) adds a Doc tag and filters the tree by it:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/doc-tags-workspace \
    --script docs/ui-lab/doc-tags.txt --out target/ui-lab/doc-tags
```

[`doc-wiki.txt`](ui-lab/doc-wiki.txt) marks a page as a Wiki page and filters:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/doc-wiki-workspace \
    --script docs/ui-lab/doc-wiki.txt --out target/ui-lab/doc-wiki
```

The workspace folder must exist first; the script creates the Doc inside it.

[`docs-view.txt`](ui-lab/docs-view.txt) adds a Docs view to a List, creates a
page there, renames it in the Docs hub, and captures the scoped list:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-view-workspace \
    --script docs/ui-lab/docs-view.txt --out target/ui-lab/docs-view
```

[`docs-icons-covers.txt`](ui-lab/docs-icons-covers.txt) creates a Doc, opens the
emoji picker, searches for an icon, chooses a gradient cover, and captures a
second Doc that keeps the default page glyph:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-icons-workspace \
    --script docs/ui-lab/docs-icons-covers.txt --out target/ui-lab/docs-icons-covers
```

The workspace folder must exist first. Put any reference images in
`tasks/.maham/assets/` to see them listed under "Use workspace image…".

[`docs-history.txt`](ui-lab/docs-history.txt) saves three edits to a page, then
opens the Docs header History drawer to capture the version list, rendered
version preview, line-by-line compare, and inline restore confirmation:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-history-workspace \
    --script docs/ui-lab/docs-history.txt --out target/ui-lab/docs-history
```

Seed the scratch workspace with one page at
`tasks/.maham-docs/product-handbook.md` (title "Product handbook" and a short
Markdown body) first; the script creates the versions itself.

[`docs-history-empty.txt`](ui-lab/docs-history-empty.txt) opens the same drawer
for a page with no saved versions to capture the empty state. Use a separate
workspace so history from the previous script is not reused:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-history-empty-workspace \
    --script docs/ui-lab/docs-history-empty.txt --out target/ui-lab/docs-history
```

Both workspaces must exist before the run.

[`docs-media.txt`](ui-lab/docs-media.txt) creates a page, inserts a workspace
image and two files through the Docs toolbar pickers, adds a missing image and a
Figma link, then captures the picker and the safe preview cards:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-media-workspace \
    --script docs/ui-lab/docs-media.txt --out target/ui-lab/docs-media
```

Seed `tasks/.maham/assets/launch.png`, `tasks/.maham/assets/brief.pdf`, and
`tasks/.maham/assets/walkthrough.mp4` in that workspace first. The script creates
the Doc itself. Nothing is fetched: the preview shows file cards, a bookmark card
with provider name, and placeholder cards for missing assets.

[`docs-slash.txt`](ui-lab/docs-slash.txt) creates a page, types `/head` to filter
the floating slash menu, inserts a callout, picks a person with the Mention
command, captures the full block menu near the caret, and renders the callout
with a highlighted mention in Preview:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-slash-workspace \
    --script docs/ui-lab/docs-slash.txt --out target/ui-lab/docs-slash
```

The scratch workspace folder must exist first. A fresh workspace ships with one
person (You), so `click "Mention You"` resolves without extra setup.

[`docs-comments.txt`](ui-lab/docs-comments.txt) opens the Docs header Comments
drawer, posts two comments through the compose box, leaves a draft in the
composer, and opens the mention picker:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-comments-workspace \
    --script docs/ui-lab/docs-comments.txt --out target/ui-lab/docs-comments
```

Seed `tasks/.maham-docs/product-handbook.md` with a title and a short body in a
fresh workspace first; the script creates the comments itself.

[`docs-comments-empty.txt`](ui-lab/docs-comments-empty.txt) opens the same drawer
for a page with no comments to capture the empty state and compose box. Use a
separate workspace so comments from the previous script are not reused:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-comments-empty-workspace \
    --script docs/ui-lab/docs-comments-empty.txt --out target/ui-lab/docs-comments
```

Both comments workspaces must exist before the run.

[`docs-management.txt`](ui-lab/docs-management.txt) opens the Docs hub, sorts the
tree by title, filters it to Favorites, switches to the Archived list with its
muted Restore rows, then duplicates a page from the row context menu:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/docs-management-workspace \
    --script docs/ui-lab/docs-management.txt --out target/ui-lab/docs-management
```

Seed the scratch workspace with six pages under `tasks/.maham-docs/`: a favorite
"Product handbook" with a favorite "Design system" child, a favorite "Launch
checklist", "Team onboarding", an archived "Old roadmap", and an archived
"Deprecated API" child of Old roadmap. The script creates the duplicate itself.

[`workspace-personal-profiles.txt`](ui-lab/workspace-personal-profiles.txt) opens
Settings and saves a workspace display name, description, slug, and colour, then
saves the current person's local profile. It captures the saved sections and the
switcher pill:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/workspace-personal-profiles.txt \
    --out target/ui-lab/workspace-profiles
```

[`task-type-manager.txt`](ui-lab/task-type-manager.txt) opens the workspace task
type manager, adds a Research type with a custom colour and icon, and captures
the catalogue, add form, edit form, and delete confirmation:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/task-type-manager.txt \
    --out target/ui-lab/task-type-manager
```

[`list-templates.txt`](ui-lab/list-templates.txt) saves a list from Settings,
then applies the snapshot into another list and captures the save, saved, apply,
and created states. Seed the scratch workspace with a `Work/Blueprint` list
containing two tasks; the script clicks that list first so it is preselected:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-template-workspace \
    --script docs/ui-lab/list-templates.txt --out target/ui-lab/list-templates
```

[`folder-templates.txt`](ui-lab/folder-templates.txt) saves the first folder
from Settings, then recreates it inside another space and captures the save,
apply, and created states. It needs a workspace with at least one folder:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/folder-template-workspace \
    --script docs/ui-lab/folder-templates.txt --out target/ui-lab/folder-templates
```

[`space-templates.txt`](ui-lab/space-templates.txt) saves the first space from
Settings, then recreates it and captures the save, apply, and created states:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-template-workspace \
    --script docs/ui-lab/space-templates.txt --out target/ui-lab/space-templates
```

[`space-settings.txt`](ui-lab/space-settings.txt) edits a Space description,
colour, and icon in Settings, then archives and restores it:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-settings-workspace \
    --script docs/ui-lab/space-settings.txt --out target/ui-lab/space-settings
```

[`archive-search.txt`](ui-lab/archive-search.txt) archives a Space and filters
the archived list:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/archive-search-workspace \
    --script docs/ui-lab/archive-search.txt --out target/ui-lab/archive-search
```

[`space-settings-menu.txt`](ui-lab/space-settings-menu.txt) opens a Space's
sidebar context menu and jumps to its settings:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-settings-menu-workspace \
    --script docs/ui-lab/space-settings-menu.txt --out target/ui-lab/space-settings-menu
```

[`space-duplicate.txt`](ui-lab/space-duplicate.txt) duplicates a Space with its
folders, lists, and tasks:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-duplicate-workspace \
    --script docs/ui-lab/space-duplicate.txt --out target/ui-lab/space-duplicate
```

[`space-view-order.txt`](ui-lab/space-view-order.txt) sets a Space default view,
reorders tabs, and marks one view required:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-view-order-workspace \
    --script docs/ui-lab/space-view-order.txt --out target/ui-lab/space-view-order
```

[`space-task-type.txt`](ui-lab/space-task-type.txt) sets a Space default task
type and checks the New task dialog:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-task-type-workspace \
    --script docs/ui-lab/space-task-type.txt --out target/ui-lab/space-task-type
```

[`space-required-fields.txt`](ui-lab/space-required-fields.txt) marks a field
required and captures the completion warning:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-required-fields-workspace \
    --script docs/ui-lab/space-required-fields.txt --out target/ui-lab/space-required-fields
```

[`space-field-visibility.txt`](ui-lab/space-field-visibility.txt) hides a custom
field at the Space level:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-field-visibility-workspace \
    --script docs/ui-lab/space-field-visibility.txt --out target/ui-lab/space-field-visibility
```

[`list-settings.txt`](ui-lab/list-settings.txt) edits a List's description,
colour, icon, dates, and owner, archives and restores it, duplicates it, then
checks the sidebar branding:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-settings-workspace \
    --script docs/ui-lab/list-settings.txt --out target/ui-lab/list-settings
```

[`search-operators.txt`](ui-lab/search-operators.txt) opens global search and
filters with `status:`, `list:`, and `assignee:` operators:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/search-operators-workspace \
    --script docs/ui-lab/search-operators.txt --out target/ui-lab/search-operators
```

[`search-people.txt`](ui-lab/search-people.txt) searches for a person and opens
their profile from the result:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/search-people-workspace \
    --script docs/ui-lab/search-people.txt --out target/ui-lab/search-people
```

[`search-files.txt`](ui-lab/search-files.txt) searches attachment names and
opens the owning task's Files tab:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/search-files-workspace \
    --script docs/ui-lab/search-files.txt --out target/ui-lab/search-files
```

[`search-views.txt`](ui-lab/search-views.txt) searches for a saved view and
opens it:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/search-views-workspace \
    --script docs/ui-lab/search-views.txt --out target/ui-lab/search-views
```

[`search-dashboard.txt`](ui-lab/search-dashboard.txt) searches for the Dashboard
page and opens it:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/search-dashboard-workspace \
    --script docs/ui-lab/search-dashboard.txt --out target/ui-lab/search-dashboard
```

[`search-command-bar.txt`](ui-lab/search-command-bar.txt) opens the ClickUp-style
Command Bar from the top search pill, previews a result, walks the Filter, kind
chip and Sort popovers, runs a slash command, and captures the Spaces sidebar:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --size 1920x1040 \
    --script docs/ui-lab/search-command-bar.txt --out target/ui-lab/search-command-bar
```

[`clickup-shell.txt`](ui-lab/clickup-shell.txt) captures the ClickUp 3.5 shell:
rail order, More popover, Planner/Teams pages, the unified Command Bar opened
with `Ctrl+K`, and the Spaces sidebar:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --size 1920x1040 \
    --script docs/ui-lab/clickup-shell.txt --out target/ui-lab/clickup-shell
```

[`shell-sidebar-parity.txt`](ui-lab/shell-sidebar-parity.txt) captures the shell
follow-up: workspace switcher, configurable quick actions, location-header
actions, sidebar contextual menu, custom sections with live-preview customizer,
and the Tray pin flow:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --size 1920x1040 \
    --script docs/ui-lab/shell-sidebar-parity.txt --out target/ui-lab/shell-sidebar-parity
```

[`custom-commands.txt`](ui-lab/custom-commands.txt) adds a copy-text custom
command in Settings and runs it from the command palette:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/custom-commands-workspace \
    --script docs/ui-lab/custom-commands.txt --out target/ui-lab/custom-commands
```

[`palette-recent.txt`](ui-lab/palette-recent.txt) runs a command and reopens the
empty palette to show the Recent section:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/palette-recent-workspace \
    --script docs/ui-lab/palette-recent.txt --out target/ui-lab/palette-recent
```

[`list-statuses.txt`](ui-lab/list-statuses.txt) opens a List's status manager
and adds a list-only status:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-statuses-workspace \
    --script docs/ui-lab/list-statuses.txt --out target/ui-lab/list-statuses
```

[`unknown-status.txt`](ui-lab/unknown-status.txt) shows a task whose status was
written by another tool in a muted fallback group:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/unknown-status-workspace \
    --script docs/ui-lab/unknown-status.txt --out target/ui-lab/unknown-status
```

[`advance-status.txt`](ui-lab/advance-status.txt) advances a task through its
row context menu:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/advance-status-workspace \
    --script docs/ui-lab/advance-status.txt --out target/ui-lab/advance-status
```

[`subtask-progress.txt`](ui-lab/subtask-progress.txt) shows a parent task's
subtask progress ring:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/subtask-progress-workspace \
    --script docs/ui-lab/subtask-progress.txt --out target/ui-lab/subtask-progress
```

[`status-template.txt`](ui-lab/status-template.txt) saves and reapplies a status
catalogue:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/status-template-workspace \
    --script docs/ui-lab/status-template.txt --out target/ui-lab/status-template
```

[`view-search.txt`](ui-lab/view-search.txt) narrows the current list with the
view search field:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/view-search-workspace \
    --script docs/ui-lab/view-search.txt --out target/ui-lab/view-search
```

[`required-fields.txt`](ui-lab/required-fields.txt) marks a custom field required
and completes an empty task to show the warning. It expects a `Client` text
field in the workspace:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/required-fields-workspace \
    --script docs/ui-lab/required-fields.txt --out target/ui-lab/required-fields
```

[`list-field-order.txt`](ui-lab/list-field-order.txt) shows the per-List field
order and visibility controls. It expects `Client` and `Region` text fields:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-field-order-workspace \
    --script docs/ui-lab/list-field-order.txt --out target/ui-lab/list-field-order
```

[`field-scope.txt`](ui-lab/field-scope.txt) creates a List-scoped custom field,
shows it in that List's table, then shows another List without it:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/field-scope-workspace \
    --script docs/ui-lab/field-scope.txt --out target/ui-lab/field-scope
```

[`task-type-scope.txt`](ui-lab/task-type-scope.txt) creates a List-scoped task
type and shows it in that List's New task dialog but not another List's:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/task-type-scope-workspace \
    --script docs/ui-lab/task-type-scope.txt --out target/ui-lab/task-type-scope
```

[`list-task-type.txt`](ui-lab/list-task-type.txt) sets a List's default task
type and opens New task to show it preselected:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-task-type-workspace \
    --script docs/ui-lab/list-task-type.txt --out target/ui-lab/list-task-type
```

[`list-default-view.txt`](ui-lab/list-default-view.txt) sets a List's default
view and reopens the List to apply it:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-default-view-workspace \
    --script docs/ui-lab/list-default-view.txt --out target/ui-lab/list-default-view
```

[`list-templates-create.txt`](ui-lab/list-templates-create.txt) creates a List
from a saved template with date shifting. It expects a `Sprint template` list
template in the workspace:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-templates-create-workspace \
    --script docs/ui-lab/list-templates-create.txt --out target/ui-lab/list-templates-create
```

[`list-view-order.txt`](ui-lab/list-view-order.txt) shows per-List view ordering
and required-view controls:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-view-order-workspace \
    --script docs/ui-lab/list-view-order.txt --out target/ui-lab/list-view-order
```

[`list-id-prefix.txt`](ui-lab/list-id-prefix.txt) sets a List task ID prefix:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-id-prefix-workspace \
    --script docs/ui-lab/list-id-prefix.txt --out target/ui-lab/list-id-prefix
```

[`list-overview.txt`](ui-lab/list-overview.txt) opens a List's overview panel:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/list-overview-workspace \
    --script docs/ui-lab/list-overview.txt --out target/ui-lab/list-overview
```

[`space-id-prefix.txt`](ui-lab/space-id-prefix.txt) sets a Space default task
ID prefix for its Lists:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-id-prefix-workspace \
    --script docs/ui-lab/space-id-prefix.txt --out target/ui-lab/space-id-prefix
```

[`folder-settings.txt`](ui-lab/folder-settings.txt) edits a Folder's local
description, colour, and icon, archives and restores it, then checks the sidebar
glyph:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/folder-settings-workspace \
    --script docs/ui-lab/folder-settings.txt --out target/ui-lab/folder-settings
```

[`folder-overview.txt`](ui-lab/folder-overview.txt) opens a Folder's summary:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/folder-overview-workspace \
    --script docs/ui-lab/folder-overview.txt --out target/ui-lab/folder-overview
```

[`folder-move.txt`](ui-lab/folder-move.txt) drags a Folder onto another Space
and captures the moved tree with its confirmation toast:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/folder-move-workspace \
    --script docs/ui-lab/folder-move.txt --out target/ui-lab/folder-move
```

[`subfolder.txt`](ui-lab/subfolder.txt) creates a subfolder under a folder,
then creates a list inside it and captures the nested sidebar:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/subfolder-workspace \
    --script docs/ui-lab/subfolder.txt --out target/ui-lab/subfolder
```

[`subfolder-drag.txt`](ui-lab/subfolder-drag.txt) drags a subfolder onto
another top-level folder and captures the moved tree:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/subfolder-drag-workspace \
    --script docs/ui-lab/subfolder-drag.txt --out target/ui-lab/subfolder-drag
```

[`folder-duplicate.txt`](ui-lab/folder-duplicate.txt) duplicates a Folder with
its lists and tasks:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/folder-duplicate-workspace \
    --script docs/ui-lab/folder-duplicate.txt --out target/ui-lab/folder-duplicate
```

[`folder-default-view.txt`](ui-lab/folder-default-view.txt) sets and applies a
Folder default view:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/folder-default-view-workspace \
    --script docs/ui-lab/folder-default-view.txt --out target/ui-lab/folder-default-view
```

[`folder-view-order.txt`](ui-lab/folder-view-order.txt) reorders Folder view
tabs and marks one required:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/folder-view-order-workspace \
    --script docs/ui-lab/folder-view-order.txt --out target/ui-lab/folder-view-order
```

[`folder-statuses.txt`](ui-lab/folder-statuses.txt) adds a Folder status:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/folder-statuses-workspace \
    --script docs/ui-lab/folder-statuses.txt --out target/ui-lab/folder-statuses
```

[`related-tasks.txt`](ui-lab/related-tasks.txt) opens a task, adds a related-task
link, and captures the panel section:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/related-workspace \
    --script docs/ui-lab/related-tasks.txt --out target/ui-lab/related-tasks
```

[`template-picker.txt`](ui-lab/template-picker.txt) opens the sidebar New menu,
browses templates by kind, and applies a space template:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/space-template-workspace \
    --script docs/ui-lab/template-picker.txt --out target/ui-lab/template-picker
```

[`task-cover.txt`](ui-lab/task-cover.txt) adds a task cover from an attached
image and captures the picker and banner:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/cover-workspace \
    --script docs/ui-lab/task-cover.txt --out target/ui-lab/task-cover
```

[`merge-tasks.txt`](ui-lab/merge-tasks.txt) opens a task's More menu and captures
the merge dialog:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/merge-workspace \
    --script docs/ui-lab/merge-tasks.txt --out target/ui-lab/merge-tasks
```

[`relationships-tab.txt`](ui-lab/relationships-tab.txt) opens the inspector's
Relationships tab:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/related-workspace \
    --script docs/ui-lab/relationships-tab.txt --out target/ui-lab/relationships-tab
```

[`move-task.txt`](ui-lab/move-task.txt) opens the task panel's Move to List
submenu:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/move-workspace \
    --script docs/ui-lab/move-task.txt --out target/ui-lab/move-task
```

[`task-context-menu.txt`](ui-lab/task-context-menu.txt) right-clicks a List/Table
row and captures the context menu:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/context-menu-workspace \
    --script docs/ui-lab/task-context-menu.txt --out target/ui-lab/task-context-menu
```

[`autosave-state.txt`](ui-lab/autosave-state.txt) opens a task and captures the
header save indicator:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/autosave-workspace \
    --script docs/ui-lab/autosave-state.txt --out target/ui-lab/autosave-state
```

[`attachment-zoom.txt`](ui-lab/attachment-zoom.txt) opens an image attachment,
zooms, rotates, flips, crops, resizes, compresses, restores, and compares a
version:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/cover-workspace \
    --script docs/ui-lab/attachment-zoom.txt --out target/ui-lab/attachment-zoom
```

[`relationships-collapsed.txt`](ui-lab/relationships-collapsed.txt) collapses the
Relationships sections to summary counts:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/related-workspace \
    --script docs/ui-lab/relationships-collapsed.txt --out target/ui-lab/relationships-collapsed
```

[`tag-manager.txt`](ui-lab/tag-manager.txt) opens the Settings Tags manager and
captures the tag list with usage counts, the inline rename form, and the delete
confirmation:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/tag-manager.txt --out target/ui-lab/tag-manager
```

[`trash.txt`](ui-lab/trash.txt) deletes two demo tasks, then captures the
Settings Trash section with its entries, the permanent-delete confirmation, and
the restored task back in its list:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/trash.txt --out target/ui-lab/trash
```

[`backups-and-export.txt`](ui-lab/backups-and-export.txt) opens Settings in a
scratch workspace, creates a backup, and captures the recent backup list with the
CSV/JSON export controls:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/backups-workspace \
    --script docs/ui-lab/backups-and-export.txt --out target/ui-lab/backups-export
```

[`storage.txt`](ui-lab/storage.txt) opens Settings in a workspace with an orphan
attachment, captures the storage totals, removes the unused file, and captures
the clean totals:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/storage-workspace \
    --script docs/ui-lab/storage.txt --out target/ui-lab/storage
```

[`audit-log.txt`](ui-lab/audit-log.txt) creates two tasks and completes one in a
scratch workspace, then captures Settings → Audit log with the newest-first
table and the API and webhooks note:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/audit-workspace \
    --script docs/ui-lab/audit-log.txt --out target/ui-lab/audit-log
```

The reviewed result is checked in as
[`screenshot-audit-log.png`](screenshot-audit-log.png).

[`notifications.txt`](ui-lab/notifications.txt) creates local assignment,
comment, and status activity, then captures Settings → Notifications with every
event on, with status changes hidden and only mentions kept, with quiet hours
enabled, and with in-app notifications off. It also captures the Inbox after
each change:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/notifications.txt --out target/ui-lab/notifications
```

[`keyboard-shortcuts.txt`](ui-lab/keyboard-shortcuts.txt) opens Settings →
Keyboard shortcuts, captures a new command-palette combination, shows the
duplicate warning, and walks through the per-row reset and the Reset all
confirmation:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/keyboard-shortcuts.txt --out target/ui-lab/keyboard-shortcuts
```

[`density-and-contrast.txt`](ui-lab/density-and-contrast.txt) opens Settings →
Appearance, captures both density controls with every option described, shows
compact and tall list rows, then turns on high contrast in the dark and light
themes for both Settings and the task list:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/density-and-contrast.txt --out target/ui-lab/density-and-contrast
```

[`frozen-columns.txt`](ui-lab/frozen-columns.txt) adds columns until the table
overflows, scrolls right, and captures the frozen Name column with the Table
view's row-number gutter and with the List view (no gutter):

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/frozen-columns.txt --out target/ui-lab/frozen-columns
```

[`cell-paste.txt`](ui-lab/cell-paste.txt) copies one task's Priority cell and
pastes it into another task's Priority cell:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/cell-paste-workspace \
    --script docs/ui-lab/cell-paste.txt --out target/ui-lab/cell-paste
```

[`gallery.txt`](ui-lab/gallery.txt) creates a Gallery view and captures its
Medium and Large card sizes:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/gallery.txt --out target/ui-lab/gallery
```

[`gallery-empty.txt`](ui-lab/gallery-empty.txt) opens the same view in a scratch
workspace with no tasks to capture the empty state. Create the folder first:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/gallery-empty-workspace \
    --script docs/ui-lab/gallery-empty.txt --out target/ui-lab/gallery
```

[`subtask-rollups.txt`](ui-lab/subtask-rollups.txt) opens a List, Board, and
Gallery view, captures the direct-subtask progress on rows and cards, and shows
the task panel's parent breadcrumb plus direct and nested rollups. It ends with
subtasks hidden to confirm the shared preference removes nested rows while the
parent keeps its rollup:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/subtask-rollups-workspace \
    --script docs/ui-lab/subtask-rollups.txt --out target/ui-lab/subtask-rollups
```

Seed that workspace with one list (`Work/Projects`) containing:

- `Launch the beta` with direct children `Write release notes` (done),
  `Review the copy` (done), `Fix the onboarding`, `Polish the pricing`, and
  `Record the demo`.
- `Fix the onboarding` with children `Check the signup flow` (done) and
  `Fix the invite email`.
- `Check the signup flow` with child `Verify on mobile` (done).

The script creates no task files itself.

[`board-swimlanes.txt`](ui-lab/board-swimlanes.txt) opens the Board and enables
priority swimlanes inside each status column:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/board-swimlanes-workspace \
    --script docs/ui-lab/board-swimlanes.txt --out target/ui-lab/board-swimlanes
```

[`checklists.txt`](ui-lab/checklists.txt) builds a structured checklist on the
demo task "Draft the Q4 roadmap", then captures inline rename, an assignee and
ISO due date, the item More menu, reordering, both conversion confirmations, and
the checklist delete confirmation. It needs no seeded workspace because the new
checklist items are created through the UI:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/checklists.txt --out target/ui-lab/checklists
```

[`duplicate-task.txt`](ui-lab/duplicate-task.txt) opens the task panel's More
menu, captures the Duplicate… dialog with its defaults, turns on subtasks,
comments, and time entries while switching the destination list, then shows the
copy with its nested subtasks:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/duplicate-workspace \
    --script docs/ui-lab/duplicate-task.txt --out target/ui-lab/duplicate-task
```

Seed that scratch workspace with `Work/Projects` holding a parent, child, and
grandchild task, plus a `Personal/Errands` list. The copy lands in Errands and
the script selects the parent copy:

- `duplicate-dialog-default.png`
- `duplicate-dialog-all-options.png`
- `duplicate-result.png`

[`mind-map.txt`](ui-lab/mind-map.txt) opens a Mind Map view in a workspace with
nested tasks, captures the expanded tree, then collapses a branch to show its
hidden-descendant count:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/mind-map-workspace \
    --script docs/ui-lab/mind-map.txt --out target/ui-lab/mind-map
```

The workspace needs at least one list with a parent task and two levels of
subtasks so the screenshot shows a nested map.

[`mind-map-empty.txt`](ui-lab/mind-map-empty.txt) opens the same view in a
scratch workspace with no tasks to capture the empty state. Create the folders
first:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/mind-map-empty-workspace \
    --script docs/ui-lab/mind-map-empty.txt --out target/ui-lab/mind-map
```

[`team.txt`](ui-lab/team.txt) opens a Team view, turns on completed work, and
captures the person boxes, capacity lines, and the unassigned box, then opens a
box's `+N more` task list:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/team-workspace \
    --script docs/ui-lab/team.txt --out target/ui-lab/team
```

The workspace needs an active person registry in `tasks/.maham.yaml` and tasks
assigned to those people; include at least one unassigned task.

[`team-empty.txt`](ui-lab/team-empty.txt) opens the same view in a scratch
workspace with no tasks to capture the empty state. Create the folder first:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/team-empty-workspace \
    --script docs/ui-lab/team-empty.txt --out target/ui-lab/team
```

[`map.txt`](ui-lab/map.txt) opens a Map view with several tasks that carry
Location values, captures the low-zoom count cluster, then clicks a marker to
show the preview card:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/map-workspace \
    --script docs/ui-lab/map.txt --out target/ui-lab/map
```

The workspace needs a Location field and tasks whose `fields:` map contains
`lat,lng,label` values; several tasks close together produce the cluster.

[`map-empty.txt`](ui-lab/map-empty.txt) opens the same view without a Location
field to capture the empty state:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/map-empty-workspace \
    --script docs/ui-lab/map-empty.txt --out target/ui-lab/map
```

[`app-lock.txt`](ui-lab/app-lock.txt) sets a local passcode in Settings → App
lock, captures the settings section, locks the window, shows the wrong-passcode
error, and unlocks with Enter:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --script docs/ui-lab/app-lock.txt --out target/ui-lab/app-lock
```

The reviewed result is checked in as
[`screenshot-app-lock.png`](screenshot-app-lock.png) and
[`screenshot-app-lock-settings.png`](screenshot-app-lock-settings.png).

[`about-and-whats-new.txt`](ui-lab/about-and-whats-new.txt) opens Settings →
About in a scratch workspace, captures the build facts and local-first statement,
then opens the What's new window from About:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/help-workspace \
    --script docs/ui-lab/about-and-whats-new.txt --out target/ui-lab/help
```

[`bug-report.txt`](ui-lab/bug-report.txt) fills the local bug report form,
includes the workspace path, and captures the generated diagnostic preview:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/help-workspace \
    --script docs/ui-lab/bug-report.txt --out target/ui-lab/help
```

The scratch workspace folder must exist first. The scripts only read it and
write screenshots, never preferences.

[`create-menu.txt`](ui-lab/create-menu.txt) opens the workspace-bar **Create**
split chip, shows the shared task/Doc/Whiteboard/Dashboard/List/Folder/Space/
Goal/template menu, then creates a Doc from it:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/create-menu-workspace \
    --script docs/ui-lab/create-menu.txt --out target/ui-lab/create-menu
```

[`workspace-pages.txt`](ui-lab/workspace-pages.txt) visits Everything, My
Tasks, and Spaces Home:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/workspace-pages-workspace \
    --script docs/ui-lab/workspace-pages.txt --out target/ui-lab/workspace-pages
```

[`subgroups.txt`](ui-lab/subgroups.txt) opens the Group builder and adds a
Priority subgroup to the Status grouping:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/subgroups-workspace \
    --script docs/ui-lab/subgroups.txt --out target/ui-lab/subgroups
```

[`home-cards.txt`](ui-lab/home-cards.txt) adds the Assigned Comments, Personal
List, and Reminders cards from Manage cards:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/home-cards-workspace \
    --script docs/ui-lab/home-cards.txt --out target/ui-lab/home-cards
```

[`view-menu.txt`](ui-lab/view-menu.txt) opens the view tab context menu with
duplicate, move, pin, protect, require, default, rename, and delete actions:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/view-menu-workspace \
    --script docs/ui-lab/view-menu.txt --out target/ui-lab/view-menu
```

[`task-clipboard.txt`](ui-lab/task-clipboard.txt) copies and pastes a task,
[`group-reorder.txt`](ui-lab/group-reorder.txt) moves a priority group, and
[`goal-progress.txt`](ui-lab/goal-progress.txt) posts a goal update and shows the
progress chart:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/task-clipboard-workspace \
    --script docs/ui-lab/task-clipboard.txt --out target/ui-lab/task-clipboard

cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/group-reorder-workspace \
    --script docs/ui-lab/group-reorder.txt --out target/ui-lab/group-reorder

cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/goal-progress-workspace \
    --script docs/ui-lab/goal-progress.txt --out target/ui-lab/goal-progress
```

[`recents-history.txt`](ui-lab/recents-history.txt) opens a view, task, and the
Dashboard to show mixed Recent items, and [`priorities.txt`](ui-lab/priorities.txt)
adds a priority and shows it in the profile menu:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/recents-workspace \
    --script docs/ui-lab/recents-history.txt --out target/ui-lab/recents-history

cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/priorities-workspace \
    --script docs/ui-lab/priorities.txt --out target/ui-lab/priorities
```

[`card-resize.txt`](ui-lab/card-resize.txt) drags the Recents card's resize grip,
and [`view-reorder.txt`](ui-lab/view-reorder.txt) drags a view tab onto another:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/card-resize-workspace \
    --script docs/ui-lab/card-resize.txt --out target/ui-lab/card-resize

cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/view-reorder-workspace \
    --script docs/ui-lab/view-reorder.txt --out target/ui-lab/view-reorder
```

[`board-lane-drag.txt`](ui-lab/board-lane-drag.txt) drags a card between Board
swimlanes, and [`workload-drag.txt`](ui-lab/workload-drag.txt) moves a Workload
day cell to the next day:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/board-lane-workspace \
    --script docs/ui-lab/board-lane-drag.txt --out target/ui-lab/board-lane-drag

cargo run -p maham-ui --features ui-lab --example ui_lab -- \
    --workspace target/ui-lab/workload-drag-workspace \
    --script docs/ui-lab/workload-drag.txt --out target/ui-lab/workload-drag
```

| Step | What it does |
| --- | --- |
| `click "Label"` | Click the first widget with that exact accessible name |
| `click_nth "Label" N` | Click the N-th match (0-based) |
| `right_click "Label"` | Secondary-click the first widget with that exact name |
| `right_click_nth "Label" N` | Secondary-click the N-th match (0-based) |
| `drag "Label" DX DY` | Press the widget centre and drag by DX/DY before releasing |
| `drag_nth "Label" N DX DY` | Drag the N-th match (0-based) |
| `drag_at X Y DX DY` | Press a raw position and drag by DX/DY (for painted edges and handles) |
| `press "Label"` | Press the primary button on a widget without releasing it |
| `release_at X Y` | Release the primary button at a raw position (pair with `press`) |
| `scroll "Label" DY` | Move the pointer over a widget and send a vertical mouse-wheel event |
| `scroll_x "Label" DX` | Move the pointer over a widget and send a horizontal mouse-wheel event |
| `click_contains "Text"` | Click the first widget whose name contains the text |
| `click_at X Y` | Click a raw position, for unlabelled custom painting |
| `hover "Label"` | Move the synthetic pointer over a widget |
| `focus "Label"` | Focus a widget through AccessKit |
| `type "Text"` | Send text to the focused field |
| `key Enter` | Press a key (`Enter`, `Escape`, `Tab`, arrows, `a`-`z`, …) |
| `hotkey ctrl+s` | Press a shortcut (`ctrl`, `shift`, `alt`, `cmd` + a key) |
| `resize 1440x900` | Resize the harness |
| `shot NAME` | Render `NAME.png` into `--out` |
| `dump` | Print the current widget tree |

Before clicking, the lab scrolls the target into view. This matters inside
modals and long lists: a click at the centre of a widget that is scrolled out of
its container would otherwise hit whatever covers it.

## Naming widgets

egui only exposes widgets that publish accessible metadata. Built-in widgets
(buttons, text edits, checkboxes) do this automatically. Maham's custom-painted
widgets do it in `crates/ui-egui/src/widgets.rs` and `table.rs`:

```rust
response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
```

Task rows are named after their task title; other cells use
`"Status · Task title"`, `"Priority · Task title"`, and so on. Text fields use
`Response::accessible_name` (for example `"Task title"`, `"New task title"`,
`"Quick add task"`).

When a control cannot be found by name, prefer adding `widget_info` or
`accessible_name` over hard-coding coordinates. It makes the lab more reliable
and improves screen-reader support at the same time.

## Debugging widgets

**View → Debug inspector** opens egui's `Context::inspection_ui`, which shows
frame/pass state, input, fonts, textures, and interaction details. The menu
item and window are compiled out of release builds.

The hover callstack overlay is disabled. Re-enable it by adding the `callstack`
feature to the workspace `egui` dependency and calling
`Context::set_debug_on_hover(true)` in a debug build.

## Limitations

- The lab renders offscreen; it is not a screenshot of the live window. Native
  dialogs (folder picker, installer UI) never appear.
- The window chrome, OS text rendering, and monitor DPI are simulated by egui.
  Layout and pixels match the app's own renderer, not the operating system's
  window decorations.
- Git operations run on the engine's worker thread; use `shot` after a short
  pause in the script or check `git status` separately.
- `--workspace` writes real files. Point it at a scratch folder when a script
  creates or deletes tasks.
