# required
header_label = Sage
footer_label = © 2026 Paweł Walus — Order of Devs
locale_label = Language
theme_label = Theme

# ── Home ─────────────────────────────────────────────────────────────────────

ui_header_home = Sage
ui_home_button = Home
ui_home_title = Assistant
ui_home_no_services = Sage AI workspace is ready.
ui_home_group_services = Available Services

# ── Chat ─────────────────────────────────────────────────────────────────────

ui_chat_input_placeholder = Ask Sage anything...
ui_chat_stop = Stop
ui_chat_send_button = Send
ui_chat_welcome_message = Hello! I am Sage, your AI assistant. How can I help you today?
ui_chat_no_model_available = No model is currently selected or available.
ui_chat_user_label = You
ui_chat_ai_label = Sage

# ── Chat (dynamic) ───────────────────────────────────────────────────────────

ui_chat_thinking = Sage is thinking...
ui_chat_regenerating = Sage is regenerating...
ui_chat_edit = Edit
ui_chat_regenerate = Regenerate
ui_chat_save_submit = Save & Submit
ui_chat_error = Error
ui_chat_sources = Sources
ui_chat_source_chunk = chunk {$index}
ui_chat_status_planning = Deciding what to look up…
ui_chat_status_searching = Searching the web…
ui_chat_status_reading = Reading sources…
ui_chat_status_checking = Checking the answer against the sources…
ui_chat_status_trimmed = Earlier messages were left out, they do not fit:
ui_chat_no_models = No models available
ui_chat_switchboard_unavailable = Switchboard unavailable
ui_chat_welcome_tooltip = Hello! I am Sage...
ui_chat_attach_tooltip = Attach a file (images, pdf, txt, csv, md, html, json, yaml, source code…)
ui_chat_camera = Take a photo
ui_chat_untitled = New chat
ui_chat_delete_confirm_text = Are you sure you want to delete this conversation?
ui_chat_this_conversation = this conversation

ui_code_copy = Copy
ui_code_copied = Copied!
ui_code_copy_error = Error

# ── Sidebar ──────────────────────────────────────────────────────────────────

ui_sidebar_new_chat = New Chat
ui_sidebar_projects = Projects
ui_sidebar_new = New
ui_sidebar_history = History
ui_sidebar_files = Files

# ── Common ───────────────────────────────────────────────────────────────────

ui_common_cancel = Cancel
ui_common_delete = Delete
ui_modal_delete_title = Confirm Delete

# ── Projects ─────────────────────────────────────────────────────────────────

ui_projects_new_title = Create New Project
ui_projects_name_label = Project Name
ui_projects_create = Create

# ── Files ────────────────────────────────────────────────────────────────────

ui_file_status_ready = ready
ui_file_status_processing = processing
ui_file_status_uploaded = queued
ui_file_status_failed = failed
ui_files_retry_tooltip = Retry processing
ui_files_remove_tooltip = Cancel / remove
ui_files_download_tooltip = Download
ui_files_empty_project = No files uploaded for this project.
ui_files_delete_confirm_text = Are you sure you want to delete this file?

# ── Initializing ─────────────────────────────────────────────────────────────

ui_init_title = Preparing Sage
ui_init_subtitle = Launching the models Sage needs before you can start chatting.
ui_init_waiting = Waiting for the model service to respond…
ui_init_status_running = Running
ui_init_status_starting = Starting…
ui_init_status_queued = Queued
ui_init_status_failed = Failed
ui_init_status_unknown = Connecting…
ui_init_embedding_tag = (embedding)

# ── API error codes ──────────────────────────────────────────────────────────

api_error_internal = Something went wrong. Please try again.
api_error_invalid_value = A value in the request cannot be stored: it is too long or holds a character that is not allowed.
api_error_instance_not_found = Model instance not found
api_error_budget_user = You have used up your token budget for this month
api_error_budget_profile = The token budget of this assistant profile is used up for this month
api_error_budget_unavailable = Usage could not be checked against the token budget; try again later
api_error_embedding_model_chat = Selected model is an embedding model and cannot be used for chat
api_error_switchboard_unavailable = The model service is unavailable
api_error_stream_failed = Failed to start the chat stream
api_error_regenerate_non_assistant = Only assistant messages can be regenerated
api_error_no_parent_message = Message has no parent to regenerate from
api_error_parent_not_found = Parent message not found
api_error_no_models_available = No AI models available for regeneration
api_error_metrics_not_found = No metrics found for this profile
api_error_costs_not_found = No costs found for this user
api_error_missing_conversation_id = Missing conversation id
api_error_conversation_create_failed = Could not start the conversation
api_error_conversation_not_found = Conversation not found
api_error_project_not_found = Project not found
api_error_file_not_found = File not found
api_error_file_content_not_found = File content not found
api_error_file_scope_required = Exactly one of conversation or project must be provided
api_error_missing_file_name = Missing file name
api_error_unsupported_file_type = Unsupported file type. Allowed: images (png, jpg, webp, gif), pdf, txt, csv, md, html, json, yaml, toml, xml, and common source code files
api_error_image_not_processable = Images are not indexed for search; they are sent directly to the model with your message
api_error_file_too_large = File exceeds the maximum allowed size
api_error_file_empty = File is empty
api_error_file_limit_reached = File limit reached for this conversation/project
api_error_file_already_processing = File is already being processed
api_error_postgres_required = File storage requires a Postgres database

# ── Auth ─────────────────────────────────────────────────────────────────────

ui_login_sign_in = Sign in
ui_login_username = Username
ui_login_password = Password
ui_login_submit = Log in
ui_login_invalid_credentials = Invalid credentials
ui_logout = Log out
ui_profile_edit = Edit profile
ui_user_menu = User menu
ui_menu_open = Open menu
ui_menu_close = Close menu
ui_theme_toggle = Toggle theme
ui_close = Close
ui_cancel = Cancel
ui_dashboard_button = Services dashboard
ui_nav_chat = Chat
ui_chat_history = Conversations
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

# ── Browser client ───────────────────────────────────────────────────────────

ui_loading = Loading…
ui_not_found = There is nothing here.
ui_session_ended = Your session ended.
ui_sign_in = Sign in
ui_chat_error_empty = Write a message first.
ui_chat_stream_lost = The connection to the answer was lost.
ui_projects_error_name = A project needs a name (up to 120 characters).
api_error_empty_message = The message is empty
api_error_message_not_found = Message not found
api_error_edit_non_user = Only your own messages can be edited
api_error_project_name = A project needs a name (up to 120 characters)

ui_common_rename = Rename
ui_common_save = Save
ui_sidebar_conversation_menu = Chat options
ui_sidebar_search_placeholder = Search chats…
ui_sidebar_search_none = No chats found
ui_sidebar_age_today = Today
ui_sidebar_age_yesterday = Yesterday
ui_sidebar_age_week = Previous 7 days
ui_sidebar_age_month = Previous 30 days
ui_sidebar_age_older = Older
ui_chat_rename_title = Rename chat
ui_chat_rename_label = Title
api_error_empty_title = The title is empty

ui_instructions_open = Custom instructions
ui_instructions_project_open = Project instructions
ui_project_delete_open = Delete project
ui_project_delete_confirm_text = This deletes the project with all its chats and files. This cannot be undone. Delete this project?
ui_instructions_title = Custom instructions
ui_instructions_project_title = Project instructions
ui_instructions_help = What should Sage know about you, and how should it answer? This applies to all your chats.
ui_instructions_project_help = How should Sage work in the chats of this project? This comes on top of your own instructions and wins where they differ.
ui_instructions_placeholder = For example: I am a Rust developer. Keep answers short and show code first.

ui_export_menu = Export
ui_export_markdown = Download as Markdown
ui_export_json = Download as JSON
ui_export_pdf = Save as PDF (print)
ui_export_attached = Attached
ui_export_exported = Exported

ui_canvas_open = Open
ui_canvas_open_preview = Open preview
ui_canvas_preview = Preview
ui_canvas_code = Code
ui_canvas_close = Close
ui_canvas_version = Version
ui_canvas_previous = Previous version
ui_canvas_next = Next version
ui_canvas_download = Download
ui_canvas_use = Use in chat
ui_canvas_quote = Here is my current version:

ui_common_close = Close
ui_select_row = Select
ui_select_all = Select all
ui_select_none = Select none
ui_select_chats = Select
ui_select_done = Done
ui_chats_delete_selected = Delete ({ $count })
ui_chats_delete_many_text = Delete { $count } chats? This cannot be undone.
ui_share_open = Share
ui_share_title = Share this chat
ui_share_help = Anyone with the link can read a copy of this chat as it is now. Later messages are not included until you update the link. Files, sources and your instructions are never shared.
ui_share_copy = Copy link
ui_share_snapshot = Shared copy from
ui_share_update = Update link
ui_share_stop = Stop sharing
ui_share_create = Create link
ui_links_open = Shared links
ui_links_title = Shared links
ui_links_help = Chats you shared by link. Stopping a link makes it stop working at once.
ui_links_empty = You have not shared any chat.
ui_links_stop_selected = Stop selected ({ $count })
ui_memory_open = Memory
ui_memory_title = Memory
ui_memory_help = What Sage remembers about you and uses in every chat. You can add, correct by removing, or forget anything.
ui_memory_loading = Loading...
ui_memory_switch = Learn from my chats and use what I told Sage
ui_memory_empty = Nothing is remembered yet.
ui_memory_placeholder = Something to remember, e.g. I write Rust and live in Gdansk
ui_memory_add = Add
ui_memory_forget = Forget
ui_memory_forget_selected = Forget selected ({ $count })
ui_memory_forget_all = Forget all
api_error_nothing_to_share = There is nothing to share yet
api_error_empty_memory = Write something to remember
api_error_memory_known = Sage remembers that already
