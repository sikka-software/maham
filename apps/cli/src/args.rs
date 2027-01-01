//! Command line surface. Every flag is deliberately explicit so agents can
//! discover the interface from `maham-cli tools` or `--help`.

use std::path::PathBuf;

use clap::{ArgGroup, Args, Parser, Subcommand, ValueEnum};
use maham_engine::Priority;

#[derive(Debug, Parser)]
#[command(
    name = "maham-cli",
    version,
    about = "Agent-friendly command line access to Maham task workspaces",
    long_about = "Read and mutate Maham tasks and lists from a terminal.\n\n\
                  Every write goes through the Maham engine, so Markdown \
                  serialization, list folders, and task keys stay consistent \
                  with the desktop app."
)]
pub struct Cli {
    /// Workspace folder to open.
    ///
    /// Defaults to MAHAM_WORKSPACE, the current folder when it contains a
    /// tasks/ directory, or the last workspace opened by the desktop app.
    #[arg(long, global = true, value_name = "PATH")]
    pub workspace: Option<PathBuf>,

    /// Print stable JSON instead of human-readable text.
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List, inspect, create, update, move, and delete tasks.
    Tasks {
        #[command(subcommand)]
        command: TaskCommand,
    },
    /// List, create, rename, and delete list folders.
    Lists {
        #[command(subcommand)]
        command: ListCommand,
    },
    /// List, create, rename, and delete folders.
    Folders {
        #[command(subcommand)]
        command: FolderCommand,
    },
    /// List, create, rename, and delete spaces.
    Spaces {
        #[command(subcommand)]
        command: SpaceCommand,
    },
    /// Show the current workspace and its task counts.
    Workspace,
    /// Show workspace-wide counts and per-list totals.
    Summary,
    /// Read or clear the local command audit log.
    Audit {
        #[command(subcommand)]
        command: AuditCommand,
    },
    /// Commit task changes and sync with Git.
    SyncGit,
    /// Import tasks from a CSV, JSON, Markdown, or ICS file.
    Import {
        /// File to import.
        file: PathBuf,
        /// Force the format: csv, json, markdown, or ics.
        #[arg(long)]
        format: Option<String>,
    },
    /// Export tasks to a folder as CSV or JSON.
    Export {
        /// Destination folder.
        destination: PathBuf,
        /// Format: csv or json.
        #[arg(long, default_value = "csv")]
        format: String,
    },
    /// Create a timestamped workspace backup.
    Backup,
    /// List, create, and read Docs pages.
    Docs {
        #[command(subcommand)]
        command: DocCommand,
    },
    /// List, create, and submit local-first Forms.
    Forms {
        #[command(subcommand)]
        command: FormCommand,
    },
    /// List channels and send Chat messages.
    Chat {
        #[command(subcommand)]
        command: ChatCommand,
    },
    /// List and create Sprints.
    Sprints {
        #[command(subcommand)]
        command: SprintCommand,
    },
    /// Print machine-readable command definitions as JSON.
    Tools,
}

#[derive(Debug, Subcommand)]
pub enum DocCommand {
    /// List Docs pages.
    List,
    /// Create a Doc page.
    Create {
        /// Page title.
        title: String,
    },
    /// Read one Doc page by id.
    Get {
        /// Doc id.
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum FormCommand {
    /// List forms with ids and open state.
    List,
    /// Create a form with the default title/description fields.
    Create {
        /// Form name.
        name: String,
    },
    /// Submit a response; creates the destination task.
    Submit {
        /// Form id.
        form: String,
        /// Response title.
        title: String,
        /// Response description.
        #[arg(long)]
        description: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ChatCommand {
    /// List channels with unread counts.
    Channels,
    /// Create a channel.
    CreateChannel {
        /// Channel name.
        name: String,
    },
    /// Send a message to a channel id.
    Send {
        /// Channel id.
        channel: String,
        /// Message body.
        body: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum SprintCommand {
    /// List sprints with status.
    List,
    /// Create a sprint.
    Create {
        /// Sprint name.
        name: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    /// List tasks matching the optional filters.
    List(TaskListArgs),
    /// Show one task by key or bare id.
    Get {
        /// Task key (`List/id`) or bare id when it is unique.
        key: String,
    },
    /// Create a task and optionally set its fields.
    Create(CreateTaskArgs),
    /// Update fields on an existing task.
    Update(UpdateTaskArgs),
    /// Set a task's status directly.
    SetStatus {
        /// Task key (`List/id`) or bare id when it is unique.
        key: String,
        /// Status id or name.
        status: String,
    },
    /// Toggle a task between done and not done.
    Toggle {
        /// Task key (`List/id`) or bare id when it is unique.
        key: String,
    },
    /// Move a task to a list, or back to the inbox.
    Move(MoveTaskArgs),
    /// Delete a task.
    Delete {
        /// Task key (`List/id`) or bare id when it is unique.
        key: String,
        /// Confirm the deletion.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Args)]
pub struct TaskListArgs {
    /// Filter by status id or name.
    #[arg(long)]
    pub status: Option<String>,

    /// Restrict to one list folder. Use `inbox` for unfiled tasks.
    #[arg(long, conflicts_with = "inbox")]
    pub list: Option<String>,

    /// Restrict to unfiled tasks.
    #[arg(long)]
    pub inbox: bool,

    /// Filter by tag (with or without a leading #).
    #[arg(long, value_name = "TAG")]
    pub tag: Option<String>,

    /// Search titles, notes, and tags.
    #[arg(long)]
    pub query: Option<String>,

    /// Only tasks due today or overdue.
    #[arg(long, conflicts_with = "status")]
    pub due_today: bool,

    /// Stop after this many tasks.
    #[arg(long, value_name = "N")]
    pub limit: Option<usize>,
}

#[derive(Debug, Args)]
pub struct CreateTaskArgs {
    /// Task title.
    #[arg(long)]
    pub title: String,

    /// List folder to file the task under.
    #[arg(long)]
    pub list: Option<String>,

    /// Initial status id or name.
    #[arg(long)]
    pub status: Option<String>,

    /// Initial priority.
    #[arg(long, value_enum)]
    pub priority: Option<PriorityArg>,

    /// Initial numeric rank (higher is more important).
    #[arg(long, value_name = "NUMBER", allow_hyphen_values = true)]
    pub rank: Option<f64>,

    /// Due date (`YYYY-MM-DD`, `today`, `tomorrow`, or `none`).
    #[arg(long, value_name = "DATE")]
    pub due: Option<String>,

    /// Tag to add. Repeat for multiple tags.
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,

    /// Markdown body.
    #[arg(long, conflicts_with = "body_file")]
    pub body: Option<String>,

    /// Read the Markdown body from a file, or `-` for stdin.
    #[arg(long, value_name = "PATH", conflicts_with = "body")]
    pub body_file: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct UpdateTaskArgs {
    /// Task key (`List/id`) or bare id when it is unique.
    pub key: String,

    /// Replace the title.
    #[arg(long)]
    pub title: Option<String>,

    /// Replace the status.
    #[arg(long)]
    pub status: Option<String>,

    /// Replace the priority.
    #[arg(long, value_enum)]
    pub priority: Option<PriorityArg>,

    /// Replace the numeric rank (higher is more important).
    #[arg(
        long,
        value_name = "NUMBER",
        allow_hyphen_values = true,
        conflicts_with = "clear_rank"
    )]
    pub rank: Option<f64>,

    /// Clear the numeric rank.
    #[arg(long)]
    pub clear_rank: bool,

    /// Replace the due date (`YYYY-MM-DD`, `today`, `tomorrow`, or `none`).
    #[arg(long, value_name = "DATE", conflicts_with = "clear_due")]
    pub due: Option<String>,

    /// Clear the due date.
    #[arg(long)]
    pub clear_due: bool,

    /// Replace all tags. Repeat for multiple tags.
    #[arg(long = "tag", value_name = "TAG", conflicts_with = "clear_tags")]
    pub tags: Vec<String>,

    /// Remove all tags.
    #[arg(long)]
    pub clear_tags: bool,

    /// Replace the Markdown body.
    #[arg(long, conflicts_with = "body_file")]
    pub body: Option<String>,

    /// Read the Markdown body from a file, or `-` for stdin.
    #[arg(long, value_name = "PATH", conflicts_with = "body")]
    pub body_file: Option<PathBuf>,
}

#[derive(Debug, Args)]
#[command(group(
    ArgGroup::new("target")
        .required(true)
        .args(["list", "inbox"])
))]
pub struct MoveTaskArgs {
    /// Task key (`List/id`) or bare id when it is unique.
    pub key: String,

    /// Destination list folder.
    #[arg(long)]
    pub list: Option<String>,

    /// Move the task back to the inbox.
    #[arg(long)]
    pub inbox: bool,
}

#[derive(Debug, Subcommand)]
pub enum ListCommand {
    /// List list folders and their task counts.
    List,
    /// Create a list folder inside a space.
    Create {
        /// List name.
        name: String,
        /// Space to create it in. Defaults to the first space.
        #[arg(long)]
        space: Option<String>,
        /// Folder to create the list inside.
        #[arg(long)]
        folder: Option<String>,
    },
    /// Rename a list folder and update its task keys.
    Rename {
        /// Current list identity (`Space/List`) or unique name.
        from: String,
        /// New list name.
        to: String,
    },
    /// Move a list to another space or folder, keeping its name.
    Move {
        /// Current list identity (`Space/List` or `Space/Folder/List`) or unique name.
        from: String,
        /// Destination space. Defaults to the list's current space.
        #[arg(long)]
        space: Option<String>,
        /// Destination folder inside the space.
        #[arg(long)]
        folder: Option<String>,
    },
    /// Delete a list, moving its tasks to the inbox first.
    Delete {
        /// List identity (`Space/List`) or unique name.
        name: String,
        /// Confirm the deletion.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum FolderCommand {
    /// List folders and the lists they contain.
    List,
    /// Create a folder inside a space.
    Create {
        /// Folder name.
        name: String,
        /// Space to create it in. Defaults to the first space.
        #[arg(long)]
        space: Option<String>,
    },
    /// Rename a folder and update its lists and task keys.
    Rename {
        /// Current folder identity (`Space/Folder`) or unique name.
        from: String,
        /// New folder name.
        to: String,
    },
    /// Delete an empty folder. Its lists must be removed first.
    Delete {
        /// Folder identity (`Space/Folder`) or unique name.
        name: String,
        /// Confirm the deletion.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum SpaceCommand {
    /// List spaces with their folders and lists.
    List,
    /// Create a space.
    Create {
        /// Space name.
        name: String,
    },
    /// Rename a space and update its folders, lists, and task keys.
    Rename {
        /// Current space name.
        from: String,
        /// New space name.
        to: String,
    },
    /// Delete an empty space. Its folders and lists must be removed first.
    Delete {
        /// Space name.
        name: String,
        /// Confirm the deletion.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    /// Show recorded commands, newest first.
    List(AuditListArgs),
    /// Clear the local audit log. Clearing is not recorded as an entry.
    Clear {
        /// Confirm the clear.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Args)]
pub struct AuditListArgs {
    /// Stop after this many matching entries.
    #[arg(long, value_name = "N", default_value_t = 50)]
    pub limit: usize,

    /// Filter by command, actor, task key, or summary.
    #[arg(long, value_name = "TEXT")]
    pub filter: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PriorityArg {
    #[value(alias = "no_priority", alias = "no-priority")]
    None,
    #[value(alias = "minor", alias = "later")]
    Low,
    #[value(alias = "medium", alias = "default")]
    Normal,
    #[value(alias = "critical")]
    High,
    Urgent,
}

impl From<PriorityArg> for Priority {
    fn from(value: PriorityArg) -> Self {
        match value {
            PriorityArg::None => Priority::None,
            PriorityArg::Low => Priority::Low,
            PriorityArg::Normal => Priority::Normal,
            PriorityArg::High => Priority::High,
            PriorityArg::Urgent => Priority::Urgent,
        }
    }
}
