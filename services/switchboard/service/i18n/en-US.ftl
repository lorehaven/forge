# required
header_label = Switchboard
footer_label = © 2026 Paweł Walus — Order of Devs
locale_label = Language
theme_label = Theme

# ── Home ─────────────────────────────────────────────────────────────────────

ui_header_home = Switchboard
ui_home_button = Home
ui_home_title = Services
ui_home_no_services = No services are currently enabled.
ui_home_group_services = Available Services

ui_service_models_dashboard_title = AI Models Registry
ui_service_models_dashboard_desc = Browse available models.

ui_service_inference_management_title = Inference
ui_service_inference_management_desc = Manage running model servers (bellows, vLLM) and launch new ones.

# ── Models Dashboard ─────────────────────────────────────────────────────────

ui_common_cancel = Cancel
ui_header_dashboard = Dashboard
ui_header_models = Models
ui_models_search_placeholder = Search models...
ui_models_gpu_total = Total:
ui_models_gpu_free = Free:
ui_models_sort_name_asc = name ▴
ui_models_sort_name_desc = name ▾
ui_models_sort_params_asc = params ▴
ui_models_sort_params_desc = params ▾
ui_models_sort_vram_asc = vram ▴
ui_models_sort_vram_desc = vram ▾
ui_models_tab_all = All
ui_models_tab_hf = HF
ui_models_tab_gguf = GGUF
ui_models_filter_all_quants = all quants
ui_models_filter_all_contexts = all contexts
ui_models_filter_vllm_only = vLLM only
ui_header_inference = Inference
ui_inference_launch_new = Launch Instance
ui_inference_running_instances = Running Instances
ui_inference_launch_modal_title = Launch Instance
ui_inference_form_model = Model
ui_inference_form_host = Host
ui_inference_form_port = Port
ui_inference_form_namespace = Namespace
ui_inference_form_quant = Quantization
ui_inference_form_dtype = Dtype
ui_inference_form_device = Device
ui_inference_form_engine = Engine
ui_inference_form_limit_mm = Multimodal Limit
ui_inference_form_max_len = Max Model Len
ui_inference_form_gpu_util = GPU Memory Utilization
ui_inference_form_prefix_caching = Enable Prefix Caching
ui_inference_form_task = Task
ui_inference_form_tool_calling = Tool Calling
ui_inference_launch_confirm = Launch
ui_models_card_delete_tooltip = Delete Model
ui_models_card_params = Params
ui_models_card_context = Context
ui_models_card_quant = Quant
ui_models_card_layers = Layers
ui_models_card_hidden = Hidden
ui_models_card_fits_yes = Fits: YES
ui_models_card_fits_no = Fits: NO
ui_models_card_best = Best
ui_models_card_minimum = Minimum
ui_models_card_vram = VRAM
ui_models_card_margin = Margin
ui_models_card_estimate_btn = Estimates
ui_models_modal_estimates_title = Estimates
ui_models_modal_estimates_filter_all = All
ui_models_modal_estimates_filter_fits = Fits
ui_models_modal_estimates_filter_nofit = Does Not Fit
ui_models_modal_estimates_filter_all_contexts = All Contexts
ui_models_modal_estimates_filter_all_quants = All Quants
ui_models_modal_delete_title = Confirm Delete
ui_models_modal_delete_text = Are you sure you want to physically delete this model from drive?
ui_models_modal_delete_confirm = Delete
ui_models_quant_fp16 = fp16
ui_models_quant_bf16 = bf16
ui_models_quant_fp8 = fp8
ui_models_quant_int8 = int8
ui_models_quant_awq = awq
ui_models_quant_gptq = gptq
ui_models_quant_q8_0 = q8_0
ui_models_quant_q6_k = q6_k
ui_models_quant_q5_k_m = q5_k_m
ui_models_quant_q5_0 = q5_0
ui_models_quant_q4_k_m = q4_k_m
ui_models_quant_q4_0 = q4_0
ui_models_quant_q3_k_m = q3_k_m
ui_models_quant_q2_k = q2_k

# ── Models (dynamic fragments) ───────────────────────────────────────────────

ui_gpu_unavailable = GPU: n/a
ui_models_card_no_estimates = No estimates

# ── Inference ──────────────────────────────────────────────────────────

ui_inference_launch_modal_subtitle = Configure an endpoint, memory budget, and optional runtime quantization.
ui_inference_form_select_model = -- select model --
ui_inference_no_instances = No running instances
ui_inference_stop_tooltip = Stop instance
ui_inference_stop_modal_title = Stop Instance
ui_inference_stop_modal_text = Are you sure you want to stop this instance?
ui_inference_stop_modal_confirm = Stop Instance
ui_inference_unknown_model = Unknown Model
ui_inference_meta_id = ID
ui_inference_meta_namespace = Namespace
ui_inference_meta_endpoint = Endpoint
ui_inference_meta_status = Status
ui_inference_meta_started = Started
ui_inference_meta_gpu_util = GPU Util
ui_inference_meta_device = Device
ui_inference_device_gpu = GPU
ui_inference_device_cpu = CPU
ui_inference_status_running = running
ui_inference_status_starting = starting
ui_inference_status_pending = pending
ui_inference_status_failed = failed
ui_inference_status_terminating = terminating

ui_inference_fit_select_model = Select a model to estimate required VRAM.
ui_inference_fit_no_estimate = No matching estimate available.
ui_inference_fit_wont_fit_budget = Won't fit: model needs ~{ $model } GB for the selected max length, but gpu memory utilization allows only { $budget } GB
ui_inference_fit_wont_fit_free = Won't fit right now: the server will reserve ~{ $required } GB, but only { $free } GB is free
ui_inference_fit_tight = Tight fit: model needs ~{ $model } GB and the server will reserve ~{ $required } GB, leaving { $remaining } GB free
ui_inference_fit_ok = Should fit: model needs ~{ $model } GB and the server will reserve ~{ $required } GB
ui_inference_fit_note_cpu = Running on CPU - GPU VRAM fit is not evaluated. Needs a CPU-capable vLLM build.

# ── API error codes ──────────────────────────────────────────────────────────

api_error_model_name_empty = Model name cannot be empty
api_error_instance_launch_failed = Failed to launch instance
api_error_instance_stop_failed = Failed to stop instance
api_error_instance_list_failed = Failed to list instances
api_error_instance_not_found = Instance not found
api_error_invalid_model_path = Invalid model path
api_error_model_not_found = Model not found on disk
api_error_model_delete_failed = Failed to delete model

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
ui_not_found = Nothing here.
ui_session_ended = Your session ended.
ui_models_empty = No models match.
ui_gpu_label = GPU:
