# required
header_label = Sage
footer_label = © 2026 Paweł Walus — Order of Devs
locale_label = Sprache
theme_label = Design

# ── Startseite ───────────────────────────────────────────────────────────────

ui_header_home = Sage
ui_home_button = Startseite
ui_home_title = Assistent
ui_home_no_services = Der Sage-KI-Arbeitsbereich ist bereit.
ui_home_group_services = Verfügbare Dienste

# ── Chat ─────────────────────────────────────────────────────────────────────

ui_chat_input_placeholder = Frag Sage, was du möchtest...
ui_chat_stop = Stoppen
ui_chat_send_button = Senden
ui_chat_welcome_message = Hallo! Ich bin Sage, dein KI-Assistent. Wie kann ich dir heute helfen?
ui_chat_no_model_available = Derzeit ist kein Modell ausgewählt oder verfügbar.
ui_chat_user_label = Du
ui_chat_ai_label = Sage

# ── Chat (dynamisch) ─────────────────────────────────────────────────────────

ui_chat_thinking = Sage denkt nach...
ui_chat_regenerating = Sage generiert neu...
ui_chat_edit = Bearbeiten
ui_chat_regenerate = Neu generieren
ui_chat_save_submit = Speichern und senden
ui_chat_error = Fehler
ui_chat_sources = Quellen
ui_chat_source_chunk = Abschnitt {$index}
ui_chat_status_planning = Überlege, was nachzuschlagen ist…
ui_chat_status_searching = Durchsuche das Web…
ui_chat_status_reading = Lese Quellen…
ui_chat_status_checking = Prüfe die Antwort anhand der Quellen…
ui_chat_status_trimmed = Frühere Nachrichten wurden ausgelassen, sie passen nicht:
ui_chat_no_models = Keine Modelle verfügbar
ui_chat_switchboard_unavailable = Switchboard nicht erreichbar
ui_chat_welcome_tooltip = Hallo! Ich bin Sage...
ui_chat_attach_tooltip = Datei anhängen (Bilder, pdf, txt, csv, md, html, json, yaml, Quellcode…)
ui_chat_camera = Foto aufnehmen
ui_chat_untitled = Neuer Chat
ui_chat_delete_confirm_text = Möchtest du diese Unterhaltung wirklich löschen?
ui_chat_this_conversation = diese Unterhaltung

ui_code_copy = Kopieren
ui_code_copied = Kopiert!
ui_code_copy_error = Fehler

# ── Seitenleiste ─────────────────────────────────────────────────────────────

ui_sidebar_new_chat = Neuer Chat
ui_sidebar_projects = Projekte
ui_sidebar_new = Neu
ui_sidebar_history = Verlauf
ui_sidebar_files = Dateien

# ── Allgemein ────────────────────────────────────────────────────────────────

ui_common_cancel = Abbrechen
ui_common_delete = Löschen
ui_modal_delete_title = Löschen bestätigen

# ── Projekte ─────────────────────────────────────────────────────────────────

ui_projects_new_title = Neues Projekt erstellen
ui_projects_name_label = Projektname
ui_projects_create = Erstellen

# ── Dateien ──────────────────────────────────────────────────────────────────

ui_file_status_ready = bereit
ui_file_status_processing = in Verarbeitung
ui_file_status_uploaded = in Warteschlange
ui_file_status_failed = fehlgeschlagen
ui_files_retry_tooltip = Verarbeitung erneut versuchen
ui_files_remove_tooltip = Abbrechen / entfernen
ui_files_download_tooltip = Herunterladen
ui_files_empty_project = Für dieses Projekt wurden keine Dateien hochgeladen.
ui_files_delete_confirm_text = Möchtest du diese Datei wirklich löschen?

# ── Initialisierung ──────────────────────────────────────────────────────────

ui_init_title = Sage wird vorbereitet
ui_init_subtitle = Die Modelle, die Sage benötigt, werden gestartet, bevor du chatten kannst.
ui_init_waiting = Warten auf Antwort des Modelldienstes…
ui_init_status_running = Läuft
ui_init_status_starting = Startet…
ui_init_status_queued = In Warteschlange
ui_init_status_failed = Fehlgeschlagen
ui_init_status_unknown = Verbinden…
ui_init_embedding_tag = (Embedding)

# ── API-Fehlercodes ──────────────────────────────────────────────────────────

api_error_internal = Etwas ist schiefgelaufen. Bitte versuche es erneut.
api_error_invalid_value = Ein Wert in der Anfrage kann nicht gespeichert werden: er ist zu lang oder enthält ein nicht erlaubtes Zeichen.
api_error_instance_not_found = Modellinstanz nicht gefunden
api_error_budget_user = Ihr Token-Budget für diesen Monat ist aufgebraucht
api_error_budget_profile = Das Token-Budget dieses Assistentenprofils ist für diesen Monat aufgebraucht
api_error_budget_unavailable = Der Verbrauch konnte nicht mit dem Token-Budget abgeglichen werden; bitte später erneut versuchen
api_error_embedding_model_chat = Das ausgewählte Modell ist ein Embedding-Modell und kann nicht zum Chatten verwendet werden
api_error_switchboard_unavailable = Der Modelldienst ist nicht erreichbar
api_error_stream_failed = Der Chat-Stream konnte nicht gestartet werden
api_error_regenerate_non_assistant = Nur Assistentennachrichten können neu generiert werden
api_error_no_parent_message = Die Nachricht hat keine übergeordnete Nachricht zum Neugenerieren
api_error_parent_not_found = Übergeordnete Nachricht nicht gefunden
api_error_no_models_available = Keine KI-Modelle zum Neugenerieren verfügbar
api_error_metrics_not_found = Keine Metriken für dieses Profil gefunden
api_error_costs_not_found = Keine Kosten für diesen Benutzer gefunden
api_error_missing_conversation_id = Unterhaltungs-ID fehlt
api_error_conversation_create_failed = Die Unterhaltung konnte nicht gestartet werden
api_error_conversation_not_found = Unterhaltung nicht gefunden
api_error_project_not_found = Projekt nicht gefunden
api_error_file_not_found = Datei nicht gefunden
api_error_file_content_not_found = Dateiinhalt nicht gefunden
api_error_file_scope_required = Es muss genau eine Unterhaltung oder ein Projekt angegeben werden
api_error_missing_file_name = Dateiname fehlt
api_error_unsupported_file_type = Nicht unterstützter Dateityp. Erlaubt: Bilder (png, jpg, webp, gif), pdf, txt, csv, md, html, json, yaml, toml, xml und gängige Quellcode-Dateien
api_error_image_not_processable = Bilder werden nicht für die Suche indexiert; sie werden mit Ihrer Nachricht direkt an das Modell gesendet
api_error_file_too_large = Die Datei überschreitet die maximal zulässige Größe
api_error_file_empty = Die Datei ist leer
api_error_file_limit_reached = Dateilimit für diese Unterhaltung/dieses Projekt erreicht
api_error_file_already_processing = Die Datei wird bereits verarbeitet
api_error_postgres_required = Die Dateispeicherung erfordert eine Postgres-Datenbank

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
ui_nav_chat = Chat
ui_chat_history = Unterhaltungen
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

ui_loading = Lädt …
ui_not_found = Hier gibt es nichts.
ui_session_ended = Ihre Sitzung ist abgelaufen.
ui_sign_in = Anmelden
ui_chat_error_empty = Schreiben Sie zuerst eine Nachricht.
ui_chat_stream_lost = Die Verbindung zur Antwort ist abgebrochen.
ui_projects_error_name = Ein Projekt braucht einen Namen (bis zu 120 Zeichen).
api_error_empty_message = Die Nachricht ist leer
api_error_message_not_found = Nachricht nicht gefunden
api_error_edit_non_user = Nur eigene Nachrichten können bearbeitet werden
api_error_project_name = Ein Projekt braucht einen Namen (bis zu 120 Zeichen)

ui_common_rename = Umbenennen
ui_common_save = Speichern
ui_sidebar_conversation_menu = Chat-Optionen
ui_sidebar_search_placeholder = Chats durchsuchen…
ui_sidebar_search_none = Keine Chats gefunden
ui_sidebar_age_today = Heute
ui_sidebar_age_yesterday = Gestern
ui_sidebar_age_week = Letzte 7 Tage
ui_sidebar_age_month = Letzte 30 Tage
ui_sidebar_age_older = Älter
ui_chat_rename_title = Chat umbenennen
ui_chat_rename_label = Titel
api_error_empty_title = Der Titel ist leer

ui_instructions_open = Eigene Anweisungen
ui_instructions_project_open = Projektanweisungen
ui_project_delete_open = Projekt löschen
ui_project_delete_confirm_text = Das löscht das Projekt mit allen Unterhaltungen und Dateien. Das lässt sich nicht rückgängig machen. Dieses Projekt löschen?
ui_instructions_title = Eigene Anweisungen
ui_instructions_project_title = Projektanweisungen
ui_instructions_help = Was soll Sage über dich wissen, und wie soll es antworten? Das gilt für alle deine Chats.
ui_instructions_project_help = Wie soll Sage in den Chats dieses Projekts arbeiten? Das gilt zusätzlich zu deinen eigenen Anweisungen und hat bei Abweichungen Vorrang.
ui_instructions_placeholder = Zum Beispiel: Ich bin Rust-Entwickler. Antworte kurz und zeige zuerst den Code.

ui_export_menu = Exportieren
ui_export_markdown = Als Markdown herunterladen
ui_export_json = Als JSON herunterladen
ui_export_pdf = Als PDF speichern (Drucken)
ui_export_attached = Angehängt
ui_export_exported = Exportiert

ui_canvas_open = Öffnen
ui_canvas_open_preview = Vorschau öffnen
ui_canvas_preview = Vorschau
ui_canvas_code = Code
ui_canvas_close = Schließen
ui_canvas_version = Version
ui_canvas_previous = Vorherige Version
ui_canvas_next = Nächste Version
ui_canvas_download = Herunterladen
ui_canvas_use = Im Chat verwenden
ui_canvas_quote = Hier ist meine aktuelle Version:

ui_common_close = Schließen
ui_select_row = Zeile auswählen
ui_select_all = Alle auswählen
ui_select_none = Keine auswählen
ui_select_chats = Auswählen
ui_select_done = Fertig
ui_chats_delete_selected = Löschen ({ $count })
ui_chats_delete_many_text = { $count } Chats löschen? Das kann nicht rückgängig gemacht werden.
ui_share_open = Teilen
ui_share_title = Diesen Chat teilen
ui_share_help = Jeder mit dem Link kann eine Kopie dieses Chats im jetzigen Stand lesen. Spätere Nachrichten sind erst nach einer Aktualisierung des Links enthalten. Dateien, Quellen und deine Anweisungen werden nie geteilt.
ui_share_copy = Link kopieren
ui_share_snapshot = Geteilte Kopie vom
ui_share_update = Link aktualisieren
ui_share_stop = Teilen beenden
ui_share_create = Link erstellen
ui_links_open = Geteilte Links
ui_links_title = Geteilte Links
ui_links_help = Chats, die du per Link geteilt hast. Ein beendeter Link funktioniert sofort nicht mehr.
ui_links_empty = Du hast noch keinen Chat geteilt.
ui_links_stop_selected = Ausgewählte beenden ({ $count })
ui_memory_open = Gedächtnis
ui_memory_title = Gedächtnis
ui_memory_help = Was Sage über dich weiß und in jedem Chat nutzt. Du kannst alles hinzufügen oder vergessen lassen.
ui_memory_loading = Wird geladen...
ui_memory_switch = Aus meinen Chats lernen und nutzen, was ich Sage gesagt habe
ui_memory_empty = Noch nichts gemerkt.
ui_memory_placeholder = Etwas zum Merken, z. B. Ich schreibe Rust und wohne in Danzig
ui_memory_add = Hinzufügen
ui_memory_forget = Vergessen
ui_memory_forget_selected = Ausgewählte vergessen ({ $count })
ui_memory_forget_all = Alles vergessen
api_error_nothing_to_share = Es gibt noch nichts zu teilen
api_error_empty_memory = Schreibe etwas zum Merken
api_error_memory_known = Sage weiß das schon
