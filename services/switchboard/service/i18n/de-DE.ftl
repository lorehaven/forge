# required
header_label = Switchboard
footer_label = © 2026 Paweł Walus — Order of Devs
locale_label = Sprache
theme_label = Design

# ── Startseite ───────────────────────────────────────────────────────────────

ui_header_home = Switchboard
ui_home_button = Startseite
ui_home_title = Dienste
ui_home_no_services = Derzeit sind keine Dienste aktiviert.
ui_home_group_services = Verfügbare Dienste

ui_service_models_dashboard_title = KI-Modellregister
ui_service_models_dashboard_desc = Verfügbare Modelle durchsuchen.

ui_service_inference_management_title = Inferenz
ui_service_inference_management_desc = Laufende Modellserver (bellows, vLLM) verwalten und neue starten.

# ── Modell-Dashboard ─────────────────────────────────────────────────────────

ui_common_cancel = Abbrechen
ui_header_dashboard = Dashboard
ui_header_models = Modelle
ui_models_search_placeholder = Modelle suchen...
ui_models_gpu_total = Gesamt:
ui_models_gpu_free = Frei:
ui_models_sort_name_asc = Name ▴
ui_models_sort_name_desc = Name ▾
ui_models_sort_params_asc = Parameter ▴
ui_models_sort_params_desc = Parameter ▾
ui_models_sort_vram_asc = VRAM ▴
ui_models_sort_vram_desc = VRAM ▾
ui_models_tab_all = Alle
ui_models_tab_hf = HF
ui_models_tab_gguf = GGUF
ui_models_filter_all_quants = alle Quantisierungen
ui_models_filter_all_contexts = alle Kontexte
ui_models_filter_vllm_only = nur vLLM
ui_header_inference = Inferenz
ui_inference_launch_new = Instanz starten
ui_inference_running_instances = Laufende Instanzen
ui_inference_launch_modal_title = Instanz starten
ui_inference_form_model = Modell
ui_inference_form_host = Host
ui_inference_form_port = Port
ui_inference_form_namespace = Namespace
ui_inference_form_quant = Quantisierung
ui_inference_form_dtype = Dtype
ui_inference_form_device = Gerät
ui_inference_form_engine = Engine
ui_inference_form_limit_mm = Multimodal-Limit
ui_inference_form_max_len = Max. Modelllänge
ui_inference_form_gpu_util = GPU-Speicherauslastung
ui_inference_form_prefix_caching = Prefix-Caching aktivieren
ui_inference_form_task = Aufgabe
ui_inference_form_tool_calling = Tool-Aufrufe
ui_inference_launch_confirm = Starten
ui_models_card_delete_tooltip = Modell löschen
ui_models_card_params = Parameter
ui_models_card_context = Kontext
ui_models_card_quant = Quant
ui_models_card_layers = Schichten
ui_models_card_hidden = Verborgen
ui_models_card_fits_yes = Passt: JA
ui_models_card_fits_no = Passt: NEIN
ui_models_card_best = Beste
ui_models_card_minimum = Minimum
ui_models_card_vram = VRAM
ui_models_card_margin = Spielraum
ui_models_card_estimate_btn = Schätzungen
ui_models_modal_estimates_title = Schätzungen
ui_models_modal_estimates_filter_all = Alle
ui_models_modal_estimates_filter_fits = Passt
ui_models_modal_estimates_filter_nofit = Passt nicht
ui_models_modal_estimates_filter_all_contexts = Alle Kontexte
ui_models_modal_estimates_filter_all_quants = Alle Quantisierungen
ui_models_modal_delete_title = Löschen bestätigen
ui_models_modal_delete_text = Möchtest du dieses Modell wirklich physisch von der Festplatte löschen?
ui_models_modal_delete_confirm = Löschen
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

# ── Modelle (dynamische Fragmente) ───────────────────────────────────────────

ui_gpu_unavailable = GPU: k. A.
ui_models_card_no_estimates = Keine Schätzungen

# ── Inference-Verwaltung ──────────────────────────────────────────────────────────

ui_inference_launch_modal_subtitle = Konfiguriere einen Endpunkt, das Speicherbudget und eine optionale Laufzeit-Quantisierung.
ui_inference_form_select_model = -- Modell auswählen --
ui_inference_no_instances = Keine laufenden Instanzen
ui_inference_stop_tooltip = Instanz stoppen
ui_inference_stop_modal_title = Instanz stoppen
ui_inference_stop_modal_text = Möchtest du diese Instanz wirklich stoppen?
ui_inference_stop_modal_confirm = Instanz stoppen
ui_inference_unknown_model = Unbekanntes Modell
ui_inference_meta_id = ID
ui_inference_meta_namespace = Namespace
ui_inference_meta_endpoint = Endpunkt
ui_inference_meta_status = Status
ui_inference_meta_started = Gestartet
ui_inference_meta_gpu_util = GPU-Auslastung
ui_inference_meta_device = Gerät
ui_inference_device_gpu = GPU
ui_inference_device_cpu = CPU
ui_inference_status_running = läuft
ui_inference_status_starting = startet
ui_inference_status_pending = wartend
ui_inference_status_failed = fehlgeschlagen
ui_inference_status_terminating = wird beendet

ui_inference_fit_select_model = Wähle ein Modell, um den benötigten VRAM zu schätzen.
ui_inference_fit_no_estimate = Keine passende Schätzung verfügbar.
ui_inference_fit_wont_fit_budget = Passt nicht: Das Modell benötigt ~{ $model } GB für die gewählte maximale Länge, die GPU-Speicherauslastung erlaubt aber nur { $budget } GB
ui_inference_fit_wont_fit_free = Passt derzeit nicht: der Server reserviert ~{ $required } GB, aber nur { $free } GB sind frei
ui_inference_fit_tight = Knapper Spielraum: Das Modell benötigt ~{ $model } GB und der Server reserviert ~{ $required } GB, es bleiben { $remaining } GB frei
ui_inference_fit_ok = Sollte passen: Das Modell benötigt ~{ $model } GB und der Server reserviert ~{ $required } GB
ui_inference_fit_note_cpu = Läuft auf der CPU - GPU-VRAM-Prüfung entfällt. Erfordert einen CPU-fähigen vLLM-Build.

# ── API-Fehlercodes ──────────────────────────────────────────────────────────

api_error_model_name_empty = Der Modellname darf nicht leer sein
api_error_instance_launch_failed = Instanz konnte nicht gestartet werden
api_error_instance_stop_failed = Instanz konnte nicht gestoppt werden
api_error_instance_list_failed = Instanzen konnten nicht aufgelistet werden
api_error_instance_not_found = Instanz nicht gefunden
api_error_invalid_model_path = Ungültiger Modellpfad
api_error_model_not_found = Modell nicht auf der Festplatte gefunden
api_error_model_delete_failed = Modell konnte nicht gelöscht werden

# ── Anmeldung ────────────────────────────────────────────────────────────────

ui_login_sign_in = Anmelden
ui_login_username = Benutzername
ui_login_password = Passwort
ui_login_submit = Anmelden
ui_login_invalid_credentials = Ungültige Anmeldedaten
ui_logout = Abmelden
ui_profile_edit = Profil bearbeiten
ui_user_menu = Benutzermenü
ui_menu_open = Menü öffnen
ui_menu_close = Menü schließen
ui_theme_toggle = Design wechseln
ui_close = Schließen
ui_cancel = Abbrechen
ui_dashboard_button = Dienste-Übersicht
ui_theme_mode = Modus
ui_theme_light = Hell
ui_theme_dark = Dunkel
ui_theme_palette = Farbe
ui_palette_green = Grün
ui_palette_teal = Petrol
ui_palette_blue = Blau
ui_palette_purple = Violett
ui_palette_rose = Rosé
ui_palette_orange = Orange

# ── Browser client ───────────────────────────────────────────────────────────

ui_loading = Lädt…
ui_not_found = Hier ist nichts.
ui_session_ended = Deine Sitzung ist abgelaufen.
ui_models_empty = Keine passenden Modelle.
ui_gpu_label = GPU:
