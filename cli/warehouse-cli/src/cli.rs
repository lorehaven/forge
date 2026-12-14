use quench_args::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "warehouse", version, about = "Warehouse CLI")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Manage and query a Docker container registry
    Docker {
        #[command(subcommand)]
        command: DockerCommands,
    },
    /// Manage and query a Cargo crates registry
    Crates {
        #[command(subcommand)]
        command: CratesCommands,
    },
    /// Manage plain file storage
    Files {
        #[command(subcommand)]
        command: FilesCommands,
    },
    /// Publish and manage application builds (APKs, desktop packages)
    Artifact {
        #[command(subcommand)]
        command: ArtifactCommands,
    },
    /// Sign in to Gatehouse: mint an application token, kept in `.warehouse/secret.toml`, that the files commands send
    Login(GatehouseLoginArgs),
    /// Admin operations
    Admin {
        #[command(subcommand)]
        command: AdminCommands,
    },
}

#[derive(Debug, Args)]
pub struct GatehouseLoginArgs {
    /// Gatehouse including its base path, e.g. `https://host/gatehouse` (default: the one stored by an earlier login)
    #[arg(long)]
    pub gatehouse_url: Option<String>,
    /// Gatehouse user name (asked for when left out)
    #[arg(long)]
    pub username: Option<String>,
    /// Name of the token in Gatehouse (default: "warehouse on <host>")
    #[arg(long)]
    pub name: Option<String>,
    /// `service:action` grants the token is limited to, e.g. warehouse:write (repeatable; default: all of the owner's)
    #[arg(long)]
    pub scope: Vec<String>,
    /// Days until the token expires (default: it does not)
    #[arg(long)]
    pub days: Option<i64>,
}

// ---------------------------------------------------------------------------
// Docker
// ---------------------------------------------------------------------------

#[derive(Debug, Subcommand)]
pub enum DockerCommands {
    /// Manage configured registries
    Registry {
        #[command(subcommand)]
        command: RegistryCommands,
    },
    /// Save credentials for a registry
    Login(LoginArgs),
    /// List repositories in the docker registry catalog
    Catalog(CatalogArgs),
    /// List tags for a repository
    Tags(TagsArgs),
}

// ---------------------------------------------------------------------------
// Crates
// ---------------------------------------------------------------------------

#[derive(Debug, Subcommand)]
pub enum CratesCommands {
    /// Manage configured crates registries
    Registry {
        #[command(subcommand)]
        command: CratesRegistryCommands,
    },
    /// Save an API token for a registry
    Login(CratesLoginArgs),
    /// Search for crates by name
    Search(CratesSearchArgs),
    /// List published versions of a crate (reads the sparse index)
    Versions(CratesVersionsArgs),
    /// Yank a published crate version
    Yank(CratesYankArgs),
    /// Un-yank a previously yanked crate version
    Unyank(CratesUnyankArgs),
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

#[derive(Debug, Subcommand)]
pub enum FilesCommands {
    /// File registry management
    Registry {
        #[command(subcommand)]
        command: FilesRegistryCommands,
    },
    /// List configured file storages in the service
    Storages(FilesStoragesArgs),
    /// List directory entries
    Ls(FilesLsArgs),
    /// Upload one or more files
    Upload(FilesUploadArgs),
    /// Preview a file
    Preview(FilesPreviewArgs),
    /// Download a file
    Download(FilesDownloadArgs),
    /// Delete one file
    Delete(FilesDeleteArgs),
    /// Create, change and delete storages (needs warehouse:write)
    Storage {
        #[command(subcommand)]
        command: FilesStorageCommands,
    },
    /// List what changed in a sync-enabled storage
    Sync(FilesSyncArgs),
}

#[derive(Debug, Subcommand)]
pub enum FilesStorageCommands {
    /// Create a storage
    Create(StorageCreateArgs),
    /// Change a storage's limits or sync
    Update(StorageUpdateArgs),
    /// Delete a storage and every file in it
    Delete(StorageDeleteArgs),
}

#[derive(Debug, Args)]
pub struct StorageCreateArgs {
    /// Letters, digits, `-` and `_`
    pub storage: String,
    /// The Gatehouse user name it belongs to
    #[arg(long)]
    pub owner: String,
    /// Total size allowed, e.g. 500M or 10G (default: the service's)
    #[arg(long)]
    pub quota: Option<String>,
    /// Largest single file, e.g. 2G (default: the service's)
    #[arg(long)]
    pub max_file_size: Option<String>,
    /// Keep a change log for `files sync`
    #[arg(long)]
    pub sync: bool,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct StorageUpdateArgs {
    pub storage: String,
    /// New total size, e.g. 10G
    #[arg(long)]
    pub quota: Option<String>,
    /// New largest single file, e.g. 2G
    #[arg(long, conflicts_with = "default_max_file_size")]
    pub max_file_size: Option<String>,
    /// Go back to the service's largest single file
    #[arg(long, conflicts_with = "max_file_size")]
    pub default_max_file_size: bool,
    /// Turn the change log on or off: `true` or `false`
    #[arg(long)]
    pub sync: Option<bool>,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct StorageDeleteArgs {
    pub storage: String,
    /// Confirms that the storage and all its files are to be deleted
    #[arg(long)]
    pub yes: bool,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct FilesSyncArgs {
    pub storage: String,
    /// Only changes after this id (the last one printed by an earlier run)
    #[arg(long, default_value_t = 0)]
    pub since: i64,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum ArtifactCommands {
    /// List builds: the newest of each program, or every version of one `<program>[/<platform>]`
    List(ArtifactListArgs),
    /// Show the newest offered version of `<program>/<platform>`
    Latest(ArtifactLatestArgs),
    /// Upload a build as `<program>/<platform>/<version_code>`
    Publish(ArtifactPublishArgs),
    /// Stop offering a version, keeping it downloadable
    Yank(ArtifactVersionArgs),
    /// Offer a yanked version again
    Unyank(ArtifactVersionArgs),
}

#[derive(Debug, Args)]
pub struct ArtifactListArgs {
    pub target: Option<String>,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct ArtifactLatestArgs {
    /// `<program>/<platform>`
    pub target: String,
    /// Only this package format, e.g. deb
    #[arg(long)]
    pub format: Option<String>,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct ArtifactPublishArgs {
    /// `<program>/<platform>/<version_code>`; platform is android, linux, windows or macos
    pub target: String,
    /// The file to upload
    pub file: String,
    /// Package format, e.g. deb or exe: required for everything but android
    #[arg(long)]
    pub format: Option<String>,
    #[arg(long)]
    pub arch: Option<String>,
    /// Shown to people (default: the version code; android reads it from the APK)
    #[arg(long)]
    pub version_name: Option<String>,
    #[arg(long)]
    pub label: Option<String>,
    /// Name the download gets (default: made from the program and version)
    #[arg(long)]
    pub filename: Option<String>,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct ArtifactVersionArgs {
    /// `<program>/<platform>/<version_code>`
    pub target: String,
    /// Only this package format (default: every format of the version)
    #[arg(long)]
    pub format: Option<String>,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

// ---------------------------------------------------------------------------
// Shared registry management (used by both Docker and Crates subcommands
// via their respective RegistryCommands / CratesRegistryCommands)
// ---------------------------------------------------------------------------

#[derive(Debug, Subcommand)]
pub enum RegistryCommands {
    /// Add or update a registry config
    Add(RegistryAddArgs),
    /// List configured registries
    List,
    /// Set active registry
    Use(RegistryUseArgs),
    /// Remove a registry
    Remove(RegistryRemoveArgs),
}

#[derive(Debug, Subcommand)]
pub enum CratesRegistryCommands {
    /// Add or update a crates registry config
    Add(CratesRegistryAddArgs),
    /// List configured crates registries
    List,
    /// Set active crates registry
    Use(CratesRegistryUseArgs),
    /// Remove a crates registry
    Remove(CratesRegistryRemoveArgs),
}

#[derive(Debug, Subcommand)]
pub enum FilesRegistryCommands {
    /// Add or update a files registry config
    Add(FilesRegistryAddArgs),
    /// List configured files registries
    List,
    /// Set active files registry
    Use(FilesRegistryUseArgs),
    /// Remove a files registry
    Remove(FilesRegistryRemoveArgs),
}

// ---------------------------------------------------------------------------
// Docker args
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
pub struct RegistryAddArgs {
    /// Registry name used in local configuration
    pub name: String,
    #[allow(
        clippy::doc_markdown,
        reason = "the doc comment is the --help text, where <> would show"
    )]
    /// Registry base URL, e.g. http://registry.local:8698
    #[arg(long)]
    pub url: String,
    /// Service base path for crates/files/admin endpoints, e.g. /warehouse
    #[arg(long, default_value = "")]
    pub base_path: String,
    /// Docker API path segment, defaults to /v2
    #[arg(long, default_value = "/v2")]
    pub path: String,
    /// Docker auth service value; if omitted, derived from challenge or host
    #[arg(long)]
    pub service: Option<String>,
    /// Skip TLS certificate validation for this registry
    #[arg(long)]
    pub insecure_tls: bool,
    /// Set as current active registry
    #[arg(long)]
    pub r#use: bool,
    /// Write to ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct RegistryUseArgs {
    /// Registry name
    pub name: String,
    /// Update ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct RegistryRemoveArgs {
    /// Registry name
    pub name: String,
    /// Remove from ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct LoginArgs {
    /// Registry name; defaults to active registry from config
    #[arg(long)]
    pub registry: Option<String>,
    /// Username for basic auth to token realm
    #[arg(long)]
    pub username: String,
    /// Password for basic auth to token realm
    #[arg(long)]
    pub password: String,
    /// Save credentials to ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct CatalogArgs {
    /// Registry name; defaults to active registry from config
    #[arg(long)]
    pub registry: Option<String>,
    /// Maximum repositories to fetch in one page
    #[arg(long, default_value_t = 100)]
    pub n: usize,
}

#[derive(Debug, Args)]
pub struct TagsArgs {
    /// Repository name
    pub repository: String,
    /// Registry name; defaults to active registry from config
    #[arg(long)]
    pub registry: Option<String>,
    /// Maximum tags to fetch in one page
    #[arg(long, default_value_t = 100)]
    pub n: usize,
}

// ---------------------------------------------------------------------------
// Crates args
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
pub struct CratesRegistryAddArgs {
    /// Registry name used in local configuration
    pub name: String,
    #[allow(
        clippy::doc_markdown,
        reason = "the doc comment is the --help text, where <> would show"
    )]
    /// Registry base URL, e.g. https://registry.example.com
    #[arg(long)]
    pub url: String,
    /// Service base path for crates/files/admin endpoints, e.g. /warehouse
    #[arg(long, default_value = "")]
    pub base_path: String,
    /// Skip TLS certificate validation
    #[arg(long)]
    pub insecure_tls: bool,
    /// Set as current active crates registry
    #[arg(long)]
    pub r#use: bool,
    /// Write to ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct CratesRegistryUseArgs {
    /// Registry name
    pub name: String,
    /// Update ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct CratesRegistryRemoveArgs {
    /// Registry name
    pub name: String,
    /// Remove from ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct CratesLoginArgs {
    /// Registry name; defaults to active crates registry from config
    #[arg(long)]
    pub registry: Option<String>,
    /// API token (equivalent of `cargo login` token)
    #[arg(long)]
    pub token: String,
    /// Save token to ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct CratesSearchArgs {
    /// Search query string
    pub query: String,
    /// Registry name; defaults to active crates registry from config
    #[arg(long)]
    pub registry: Option<String>,
    /// Maximum results to return
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
}

#[derive(Debug, Args)]
pub struct CratesVersionsArgs {
    /// Crate name
    pub crate_name: String,
    /// Registry name; defaults to active crates registry from config
    #[arg(long)]
    pub registry: Option<String>,
    /// Show all versions including yanked ones
    #[arg(long)]
    pub all: bool,
}

#[derive(Debug, Args)]
pub struct CratesYankArgs {
    /// Crate name
    pub crate_name: String,
    /// Version to yank
    pub version: String,
    /// Registry name; defaults to active crates registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct CratesUnyankArgs {
    /// Crate name
    pub crate_name: String,
    /// Version to un-yank
    pub version: String,
    /// Registry name; defaults to active crates registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

// ---------------------------------------------------------------------------
// Files args
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
pub struct FilesRegistryAddArgs {
    /// Registry name used in local configuration
    pub name: String,
    #[allow(
        clippy::doc_markdown,
        reason = "the doc comment is the --help text, where <> would show"
    )]
    /// Registry base URL, e.g. http://registry.local:8698
    #[arg(long)]
    pub url: String,
    /// Service base path for crates/files/admin endpoints, e.g. /warehouse
    #[arg(long, default_value = "")]
    pub base_path: String,
    /// Skip TLS certificate validation for this registry
    #[arg(long)]
    pub insecure_tls: bool,
    /// Set as current active registry
    #[arg(long)]
    pub r#use: bool,
    /// Write to ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct FilesRegistryUseArgs {
    /// Registry name
    pub name: String,
    /// Update ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct FilesRegistryRemoveArgs {
    /// Registry name
    pub name: String,
    /// Remove from ~/.config/warehouse instead of .warehouse
    #[arg(long)]
    pub global: bool,
}

#[derive(Debug, Args)]
pub struct FilesStoragesArgs {
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct FilesLsArgs {
    /// Storage name
    pub storage: String,
    /// Path inside storage (default: root)
    #[arg(long, default_value = "")]
    pub path: String,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct FilesUploadArgs {
    /// Storage name
    pub storage: String,
    /// Local files to upload
    pub local_files: Vec<String>,
    /// Destination directory inside storage
    #[arg(long)]
    pub remote_dir: Option<String>,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct FilesPreviewArgs {
    /// Storage name
    pub storage: String,
    /// File path inside storage
    pub path: String,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct FilesDownloadArgs {
    /// Storage name
    pub storage: String,
    /// File path inside storage
    pub path: String,
    /// Output file path; if omitted, use server filename
    #[arg(long)]
    pub output: Option<String>,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct FilesDeleteArgs {
    /// Storage name
    pub storage: String,
    /// File path inside storage
    pub path: String,
    /// Registry name; defaults to active files registry from config
    #[arg(long)]
    pub registry: Option<String>,
}

// ---------------------------------------------------------------------------
// Admin commands
// ---------------------------------------------------------------------------

#[derive(Debug, Subcommand)]
pub enum AdminCommands {
    /// Run garbage collection for both Docker and crates
    Gc(AdminGcArgs),
}

#[derive(Debug, Args)]
pub struct AdminGcArgs {
    /// Registry name; defaults to active registry from config
    #[arg(long)]
    pub registry: Option<String>,
    /// Run garbage collection for Docker only
    #[arg(long)]
    pub docker: bool,
    /// Run garbage collection for crates only
    #[arg(long)]
    pub crates: bool,
}
