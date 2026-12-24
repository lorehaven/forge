# required
header_label = Warehouse
footer_label = © 2026 Paweł Walus — Order of Devs
locale_label = Language
theme_label = Theme

# ── Home ─────────────────────────────────────────────────────────────────────

ui_header_home = Warehouse
ui_home_button = Home
ui_home_title = Services
ui_home_no_services = No services are currently enabled.
ui_home_group_services = Registry Services
ui_home_group_files = File Storages

ui_service_docker_title = Docker Registry
ui_service_docker_desc = Browse images, tags, and manifests.

ui_service_crates_title = Crates Registry
ui_service_crates_desc = Browse published crates and versions.

ui_service_files_title = File Storage
ui_service_files_desc = Browse and manage plain files.

ui_service_artifacts_title = Artifact Registry
ui_service_artifacts_desc = Browse published apps for Android, Linux and Windows.

# ── Docker ───────────────────────────────────────────────────────────────────

ui_header_docker = Warehouse - Docker Repository Explorer
ui_repositories = Repositories
ui_tags = Tags
ui_tags_for = Tags for
ui_metadata = Metadata
ui_metadata_for = Metadata for
ui_col_tag = Tag
ui_col_digest = Digest
ui_col_media_type = Media Type
ui_empty_select_repo = Select a repository from the tree.
ui_empty_no_tags = No tags found.
ui_empty_select_tag = Select a tag to inspect metadata.
ui_meta_tag = Tag
ui_meta_digest = Digest
ui_meta_media_type = Media Type
ui_meta_manifest_size = Manifest Size
ui_meta_unknown = unknown

# ── Files ────────────────────────────────────────────────────────────────────

ui_header_files = Warehouse - File Storage Explorer
ui_files_storages = Storages
ui_files_entries = Entries
ui_files_entries_for = Entries for
ui_files_metadata = Metadata
ui_files_col_name = Name
ui_files_col_type = Type
ui_files_col_size = Size
ui_files_col_actions = Actions
ui_files_upload = Upload
ui_files_download_folder = Download folder
ui_files_add_folder = Add folder
ui_files_bulk_download = Bulk download
ui_files_bulk_delete = Bulk delete
ui_files_up = Up
ui_preview_back = Back to files
ui_preview_prev = Previous
ui_preview_next = Next
ui_preview_zoom_in = Zoom in
ui_preview_zoom_out = Zoom out
ui_preview_zoom_reset = Fit
ui_preview_window = Open in a new window
ui_files_empty_storages = No storages configured.
ui_files_empty_dir = Directory is empty.

# ── Crates ───────────────────────────────────────────────────────────────────

ui_header_crates = Warehouse - Crates Registry Explorer
ui_crates = Crates
ui_crates_empty = No crates published yet.

ui_versions = Versions
ui_versions_for = Versions for
ui_col_version = Version
ui_col_status = Status
ui_col_checksum = Checksum

ui_status_active = active
ui_status_yanked = yanked
ui_yank = Yank
ui_unyank = Unyank

ui_empty_select_crate = Select a crate from the list.
ui_empty_no_versions = No versions found.
ui_empty_select_version = Select a version to inspect metadata.

ui_meta_version = Version
ui_meta_status = Status
ui_meta_checksum = Checksum
ui_meta_rust_version = Rust version
ui_meta_links = Links
ui_meta_features = Features
ui_meta_deps = Dependencies

ui_deps_normal = dependencies
ui_deps_build = build-dependencies
ui_deps_dev = dev-dependencies

# ── Common ───────────────────────────────────────────────────────────────────

ui_common_cancel = Cancel
ui_common_delete = Delete
ui_modal_delete_title = Confirm Delete

# ── Docker (dynamic) ─────────────────────────────────────────────────────────

ui_docker_delete_confirm_text = Are you sure you want to delete this image?
ui_delete_image = Delete Image
ui_meta_bytes = {$size} bytes

# ── Crates (dynamic) ─────────────────────────────────────────────────────────

ui_yank_version = Yank Version
ui_unyank_version = Unyank Version

# ── Files management ─────────────────────────────────────────────────────────

ui_storages_title = Storages
ui_storages_empty = No storages are configured.
ui_storages_detail_title = Storage
ui_storages_select = Select a storage from the list.
ui_storage_static_badge = static
ui_storage_kind = Kind
ui_storage_owner = Owner
ui_storage_usage = Usage
ui_storage_max_file = Max file size
ui_storage_sync = Sync
ui_storage_sync_on = enabled
ui_storage_sync_off = disabled
ui_storage_created = Created
ui_storage_root = Root
ui_storage_files_title = Files
ui_storage_files_empty = This storage has no files.
ui_storage_files_truncated = This folder has more entries than the browser can show.
ui_storage_not_found = No such storage.
ui_storage_root_unreadable = The storage root could not be read.
ui_file_download = Download
ui_file_delete = Delete
ui_browse_open = Browse files
ui_file_preview_none = No preview available for this file type.
ui_storage_edit_title = Edit storage
ui_storage_quota_gib = Quota (GiB)
ui_storage_max_file_mib = Max file size (MiB)
ui_storage_clear_max_file = Reset max file size to default
ui_storage_save = Save changes
ui_storage_new_title = New storage
ui_storage_name = Name
ui_storage_create = Create storage
ui_storage_delete = Delete storage
ui_storage_delete_title = Delete storage
ui_storage_delete_confirm_text = Delete this storage and everything in it? This cannot be undone.

# ── Artifact management ──────────────────────────────────────────────────────

ui_header_artifacts = Warehouse - Artifact Registry Explorer
ui_artifact_programs = Programs
ui_artifact_empty = No artifacts published yet.
ui_artifact_empty_select_version = Select a version to inspect metadata.
ui_artifact_meta_program = Program
ui_artifact_meta_platform = Platform
ui_artifact_meta_format = Format
ui_artifact_meta_version_name = Version name
ui_artifact_meta_version_code = Version code
ui_artifact_meta_arch = Architecture
ui_artifact_meta_label = Label
ui_artifact_meta_min_sdk = Min SDK
ui_artifact_meta_target_sdk = Target SDK
ui_artifact_meta_filename = File name
ui_artifact_meta_size = Size
ui_artifact_meta_uploaded_by = Uploaded by
ui_artifact_meta_permissions = Permissions
ui_artifact_yank = Yank
ui_artifact_unyank = Unyank

# ── API error codes ──────────────────────────────────────────────────────────

api_error_internal = Something went wrong. Please try again.
api_error_digest_required = Manifest deletion requires a digest reference
api_error_invalid_repository = Invalid repository name
api_error_invalid_digest = Invalid digest
api_error_manifest_unknown = Manifest unknown
api_error_crate_version_not_found = Crate version not found
api_error_forbidden = You do not have permission to do that.
api_error_files_disabled = File storage is not enabled on this deployment.
api_error_artifacts_disabled = The artifact registry is not enabled on this deployment.
api_error_invalid_storage_name = Storage names may use letters, digits, - and _ only.
api_error_storage_owner_required = An owner is required.
api_error_storage_owner_unknown = No such user to own this storage.
api_error_storage_name_static_clash = A static storage already uses that name.
api_error_storage_exists = A storage with that name already exists.
api_error_storage_not_found = No such dynamic storage.
api_error_invalid_quota = Quota must be a non-negative number.
api_error_invalid_max_file = Max file size must be a non-negative number.
api_error_invalid_path = Invalid file path.
api_error_path_escapes_storage = That path resolves outside the storage.
api_error_no_dynamic_root = This deployment has no dynamic storage root configured.
api_error_file_not_found = No such file.

# ── Auth ─────────────────────────────────────────────────────────────────────

ui_login_sign_in = Sign in
ui_login_username = Username
ui_login_password = Password
ui_login_submit = Log in
ui_login_invalid_credentials = Invalid credentials
ui_logout = Log out
ui_profile_edit = Edit profile
ui_user_menu = User menu

# ── Rivet packages ───────────────────────────────────────────────────────

ui_service_rivets_title = Rivet Packages
ui_service_rivets_desc = Browse versioned Riveter overlays published for deployment.
ui_header_rivets = Warehouse - Rivet Package Explorer
ui_rivet_packages = Packages
ui_rivet_empty = No packages published yet.
ui_rivet_empty_select_version = Select a version to inspect it.
ui_rivet_meta_name = Package
ui_rivet_meta_version = Version
ui_rivet_meta_description = Description
ui_rivet_meta_namespace = Namespace
ui_rivet_meta_uploaded_by = Published by
ui_rivet_meta_published = Published
ui_rivet_meta_requires_riveter = Requires riveter
ui_rivet_meta_requires_packages = Requires packages
ui_rivet_meta_install = Install
ui_rivet_yank = Yank
ui_rivet_unyank = Unyank
api_error_rivets_disabled = The rivet package registry is not enabled on this deployment.
ui_menu_open = Open menu
ui_menu_close = Close menu
ui_theme_toggle = Toggle theme
ui_close = Close
ui_cancel = Cancel
ui_dashboard_button = Services dashboard
ui_theme_mode = Mode
ui_theme_light = Light
ui_theme_dark = Dark
ui_theme_palette = Colour
ui_palette_green = Green
ui_palette_teal = Teal
ui_palette_blue = Blue
ui_palette_purple = Purple
ui_palette_rose = Rose
ui_palette_orange = Orange
ui_nav_docker = Docker
ui_nav_crates = Crates
ui_nav_files = Files
ui_nav_artifacts = Artifacts
ui_nav_rivets = Rivets

# Browser client
ui_docker_empty = No repositories yet.
ui_file_delete_confirm_text = Delete this file? This cannot be undone.
ui_files_col_path = Path
ui_loading = Loading…
ui_not_found = There is nothing here.
ui_session_ended = Your session ended.

ui_share_button = Share this with a link
ui_share_title = Share link
ui_share_for_file = Anyone with this link can download this file, without signing in.
ui_share_for_dir = Anyone with this link can open this folder and everything in it, including the folders inside, without signing in.
ui_share_link = Link
ui_share_open = Open
ui_share_copy_hint = Select the link and copy it. Withdraw it to stop sharing.
ui_share_withdraw = Withdraw link
ui_share_withdraw_title = Withdraw link
ui_share_withdraw_text = The link stops working for everyone who has it. What it opened stays where it is.
ui_shares_title = Shared links
api_error_share_not_found = That link no longer exists.
api_error_share_storage_missing = No such storage.
ui_files_view_list = List
ui_files_view_grid = Grid
