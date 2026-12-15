# required
header_label = Sage
footer_label = © 2026 Paweł Walus — Order of Devs
locale_label = Idioma
theme_label = Tema

# ── Inicio ───────────────────────────────────────────────────────────────────

ui_header_home = Sage
ui_home_button = Inicio
ui_home_title = Asistente
ui_home_no_services = El espacio de trabajo de Sage AI está listo.
ui_home_group_services = Servicios disponibles

# ── Chat ─────────────────────────────────────────────────────────────────────

ui_chat_input_placeholder = Pregunta lo que quieras a Sage...
ui_chat_stop = Detener
ui_chat_send_button = Enviar
ui_chat_welcome_message = ¡Hola! Soy Sage, tu asistente de IA. ¿En qué puedo ayudarte hoy?
ui_chat_no_model_available = No hay ningún modelo seleccionado o disponible actualmente.
ui_chat_user_label = Tú
ui_chat_ai_label = Sage

# ── Chat (dinámico) ──────────────────────────────────────────────────────────

ui_chat_thinking = Sage está pensando...
ui_chat_regenerating = Sage está regenerando...
ui_chat_edit = Editar
ui_chat_regenerate = Regenerar
ui_chat_save_submit = Guardar y enviar
ui_chat_error = Error
ui_chat_sources = Fuentes
ui_chat_source_chunk = fragmento {$index}
ui_chat_status_planning = Decidiendo qué buscar…
ui_chat_status_searching = Buscando en la web…
ui_chat_status_reading = Leyendo las fuentes…
ui_chat_status_checking = Comprobando la respuesta con las fuentes…
ui_chat_status_trimmed = Se omitieron mensajes anteriores, no caben:
ui_chat_no_models = No hay modelos disponibles
ui_chat_switchboard_unavailable = Switchboard no disponible
ui_chat_welcome_tooltip = ¡Hola! Soy Sage...
ui_chat_attach_tooltip = Adjuntar un archivo (imágenes, pdf, txt, csv, md, html, json, yaml, código fuente…)
ui_chat_camera = Hacer una foto
ui_chat_untitled = Nuevo chat
ui_chat_delete_confirm_text = ¿Seguro que quieres eliminar esta conversación?
ui_chat_this_conversation = esta conversación

ui_code_copy = Copiar
ui_code_copied = ¡Copiado!
ui_code_copy_error = Error

# ── Barra lateral ────────────────────────────────────────────────────────────

ui_sidebar_new_chat = Nuevo chat
ui_sidebar_projects = Proyectos
ui_sidebar_new = Nuevo
ui_sidebar_history = Historial
ui_sidebar_files = Archivos

# ── Común ────────────────────────────────────────────────────────────────────

ui_common_cancel = Cancelar
ui_common_delete = Eliminar
ui_modal_delete_title = Confirmar eliminación

# ── Proyectos ────────────────────────────────────────────────────────────────

ui_projects_new_title = Crear nuevo proyecto
ui_projects_name_label = Nombre del proyecto
ui_projects_create = Crear

# ── Archivos ─────────────────────────────────────────────────────────────────

ui_file_status_ready = listo
ui_file_status_processing = procesando
ui_file_status_uploaded = en cola
ui_file_status_failed = fallido
ui_files_retry_tooltip = Reintentar el procesamiento
ui_files_remove_tooltip = Cancelar / quitar
ui_files_download_tooltip = Descargar
ui_files_empty_project = No hay archivos subidos para este proyecto.
ui_files_delete_confirm_text = ¿Seguro que quieres eliminar este archivo?

# ── Inicialización ───────────────────────────────────────────────────────────

ui_init_title = Preparando Sage
ui_init_subtitle = Lanzando los modelos que Sage necesita antes de que puedas empezar a chatear.
ui_init_waiting = Esperando la respuesta del servicio de modelos…
ui_init_status_running = En ejecución
ui_init_status_starting = Iniciando…
ui_init_status_queued = En cola
ui_init_status_failed = Fallido
ui_init_status_unknown = Conectando…
ui_init_embedding_tag = (embedding)

# ── Códigos de error de la API ───────────────────────────────────────────────

api_error_internal = Algo salió mal. Inténtalo de nuevo.
api_error_invalid_value = Un valor de la solicitud no se puede guardar: es demasiado largo o contiene un carácter no permitido.
api_error_instance_not_found = Instancia del modelo no encontrada
api_error_budget_user = Ha agotado su presupuesto de tokens de este mes
api_error_budget_profile = El presupuesto de tokens de este perfil de asistente se ha agotado este mes
api_error_budget_unavailable = No se pudo comprobar el consumo frente al presupuesto de tokens; inténtelo más tarde
api_error_embedding_model_chat = El modelo seleccionado es un modelo de embeddings y no puede usarse para chatear
api_error_switchboard_unavailable = El servicio de modelos no está disponible
api_error_stream_failed = No se pudo iniciar el flujo del chat
api_error_regenerate_non_assistant = Solo se pueden regenerar los mensajes del asistente
api_error_no_parent_message = El mensaje no tiene un padre desde el que regenerar
api_error_parent_not_found = Mensaje padre no encontrado
api_error_no_models_available = No hay modelos de IA disponibles para regenerar
api_error_metrics_not_found = No se encontraron métricas para este perfil
api_error_costs_not_found = No se encontraron costes para este usuario
api_error_missing_conversation_id = Falta el identificador de la conversación
api_error_conversation_create_failed = No se pudo iniciar la conversación
api_error_conversation_not_found = Conversación no encontrada
api_error_project_not_found = Proyecto no encontrado
api_error_file_not_found = Archivo no encontrado
api_error_file_content_not_found = Contenido del archivo no encontrado
api_error_file_scope_required = Debe indicarse exactamente una conversación o un proyecto
api_error_missing_file_name = Falta el nombre del archivo
api_error_unsupported_file_type = Tipo de archivo no compatible. Permitidos: imágenes (png, jpg, webp, gif), pdf, txt, csv, md, html, json, yaml, toml, xml y archivos de código fuente comunes
api_error_image_not_processable = Las imágenes no se indexan para búsqueda; se envían directamente al modelo con tu mensaje
api_error_file_too_large = El archivo supera el tamaño máximo permitido
api_error_file_empty = El archivo está vacío
api_error_file_limit_reached = Se alcanzó el límite de archivos para esta conversación/proyecto
api_error_file_already_processing = El archivo ya se está procesando
api_error_postgres_required = El almacenamiento de archivos requiere una base de datos Postgres

# ── Inicio de sesión ─────────────────────────────────────────────────────────

ui_login_sign_in = Iniciar sesión
ui_login_username = Nombre de usuario
ui_login_password = Contraseña
ui_login_submit = Acceder
ui_login_invalid_credentials = Credenciales no válidas
ui_logout = Cerrar sesión
ui_profile_edit = Editar perfil
ui_user_menu = Menú de usuario
ui_menu_open = Abrir menú
ui_menu_close = Cerrar menú
ui_theme_toggle = Cambiar tema
ui_close = Cerrar
ui_cancel = Cancelar
ui_dashboard_button = Panel de servicios
ui_nav_chat = Chat
ui_chat_history = Conversaciones
ui_theme_mode = Modo
ui_theme_light = Claro
ui_theme_dark = Oscuro
ui_theme_palette = Color
ui_palette_green = Verde
ui_palette_teal = Turquesa
ui_palette_blue = Azul
ui_palette_purple = Morado
ui_palette_rose = Rosa
ui_palette_orange = Naranja

# ── Browser client ───────────────────────────────────────────────────────────

ui_loading = Cargando…
ui_not_found = Aquí no hay nada.
ui_session_ended = Tu sesión ha terminado.
ui_sign_in = Iniciar sesión
ui_chat_error_empty = Escribe primero un mensaje.
ui_chat_stream_lost = Se perdió la conexión con la respuesta.
ui_projects_error_name = Un proyecto necesita un nombre (hasta 120 caracteres).
api_error_empty_message = El mensaje está vacío
api_error_message_not_found = Mensaje no encontrado
api_error_edit_non_user = Solo se pueden editar los mensajes propios
api_error_project_name = Un proyecto necesita un nombre (hasta 120 caracteres)

ui_common_rename = Renombrar
ui_common_save = Guardar
ui_sidebar_conversation_menu = Opciones del chat
ui_sidebar_search_placeholder = Buscar chats…
ui_sidebar_search_none = No se encontraron chats
ui_sidebar_age_today = Hoy
ui_sidebar_age_yesterday = Ayer
ui_sidebar_age_week = Últimos 7 días
ui_sidebar_age_month = Últimos 30 días
ui_sidebar_age_older = Anteriores
ui_chat_rename_title = Renombrar chat
ui_chat_rename_label = Título
api_error_empty_title = El título está vacío

ui_instructions_open = Instrucciones personalizadas
ui_instructions_project_open = Instrucciones del proyecto
ui_project_delete_open = Eliminar proyecto
ui_project_delete_confirm_text = Esto elimina el proyecto con todas sus conversaciones y archivos. No se puede deshacer. ¿Eliminar este proyecto?
ui_instructions_title = Instrucciones personalizadas
ui_instructions_project_title = Instrucciones del proyecto
ui_instructions_help = ¿Qué debe saber Sage sobre ti y cómo debe responder? Se aplica a todos tus chats.
ui_instructions_project_help = ¿Cómo debe trabajar Sage en los chats de este proyecto? Se suma a tus propias instrucciones y prevalece donde difieran.
ui_instructions_placeholder = Por ejemplo: Soy desarrollador de Rust. Respuestas breves y el código primero.

ui_export_menu = Exportar
ui_export_markdown = Descargar como Markdown
ui_export_json = Descargar como JSON
ui_export_pdf = Guardar como PDF (imprimir)
ui_export_attached = Adjunto
ui_export_exported = Exportado

ui_canvas_open = Abrir
ui_canvas_open_preview = Abrir vista previa
ui_canvas_preview = Vista previa
ui_canvas_code = Código
ui_canvas_close = Cerrar
ui_canvas_version = Versión
ui_canvas_previous = Versión anterior
ui_canvas_next = Versión siguiente
ui_canvas_download = Descargar
ui_canvas_use = Usar en el chat
ui_canvas_quote = Esta es mi versión actual:

ui_common_close = Cerrar
ui_select_row = Seleccionar fila
ui_select_all = Seleccionar todo
ui_select_none = No seleccionar nada
ui_select_chats = Seleccionar
ui_select_done = Listo
ui_chats_delete_selected = Eliminar ({ $count })
ui_chats_delete_many_text = ¿Eliminar { $count } chats? No se puede deshacer.
ui_share_open = Compartir
ui_share_title = Compartir este chat
ui_share_help = Cualquiera con el enlace puede leer una copia de este chat tal como está ahora. Los mensajes posteriores no se incluyen hasta que actualices el enlace. Los archivos, las fuentes y tus instrucciones nunca se comparten.
ui_share_copy = Copiar enlace
ui_share_snapshot = Copia compartida del
ui_share_update = Actualizar enlace
ui_share_stop = Dejar de compartir
ui_share_create = Crear enlace
ui_links_open = Enlaces compartidos
ui_links_title = Enlaces compartidos
ui_links_help = Chats que compartiste con un enlace. Al detener un enlace deja de funcionar al instante.
ui_links_empty = Todavía no has compartido ningún chat.
ui_links_stop_selected = Detener seleccionados ({ $count })
ui_memory_open = Memoria
ui_memory_title = Memoria
ui_memory_help = Lo que Sage recuerda de ti y usa en cada chat. Puedes añadir o hacer olvidar lo que quieras.
ui_memory_loading = Cargando...
ui_memory_switch = Aprender de mis chats y usar lo que le dije a Sage
ui_memory_empty = Todavía no se recuerda nada.
ui_memory_placeholder = Algo que recordar, p. ej. Escribo Rust y vivo en Gdansk
ui_memory_add = Añadir
ui_memory_forget = Olvidar
ui_memory_forget_selected = Olvidar seleccionados ({ $count })
ui_memory_forget_all = Olvidar todo
api_error_nothing_to_share = Todavía no hay nada que compartir
api_error_empty_memory = Escribe algo que recordar
api_error_memory_known = Sage ya lo recuerda
