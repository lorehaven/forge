# required
header_label = Sage
footer_label = © 2026 Paweł Walus — Order of Devs
locale_label = Langue
theme_label = Thème

# ── Accueil ──────────────────────────────────────────────────────────────────

ui_header_home = Sage
ui_home_button = Accueil
ui_home_title = Assistant
ui_home_no_services = L'espace de travail Sage AI est prêt.
ui_home_group_services = Services disponibles

# ── Chat ─────────────────────────────────────────────────────────────────────

ui_chat_input_placeholder = Demandez ce que vous voulez à Sage...
ui_chat_stop = Arrêter
ui_chat_send_button = Envoyer
ui_chat_welcome_message = Bonjour ! Je suis Sage, votre assistant IA. Comment puis-je vous aider aujourd'hui ?
ui_chat_no_model_available = Aucun modèle n'est actuellement sélectionné ou disponible.
ui_chat_user_label = Vous
ui_chat_ai_label = Sage

# ── Chat (dynamique) ─────────────────────────────────────────────────────────

ui_chat_thinking = Sage réfléchit...
ui_chat_regenerating = Sage régénère...
ui_chat_edit = Modifier
ui_chat_regenerate = Régénérer
ui_chat_save_submit = Enregistrer et envoyer
ui_chat_error = Erreur
ui_chat_sources = Sources
ui_chat_source_chunk = fragment {$index}
ui_chat_status_planning = Je décide quoi chercher…
ui_chat_status_searching = Recherche sur le web…
ui_chat_status_reading = Lecture des sources…
ui_chat_status_checking = Vérification de la réponse avec les sources…
ui_chat_status_trimmed = Des messages précédents ont été omis, ils ne tiennent pas :
ui_chat_no_models = Aucun modèle disponible
ui_chat_switchboard_unavailable = Switchboard indisponible
ui_chat_welcome_tooltip = Bonjour ! Je suis Sage...
ui_chat_attach_tooltip = Joindre un fichier (images, pdf, txt, csv, md, html, json, yaml, code source…)
ui_chat_camera = Prendre une photo
ui_chat_untitled = Nouvelle discussion
ui_chat_delete_confirm_text = Voulez-vous vraiment supprimer cette conversation ?
ui_chat_this_conversation = cette conversation

ui_code_copy = Copier
ui_code_copied = Copié !
ui_code_copy_error = Erreur

# ── Barre latérale ───────────────────────────────────────────────────────────

ui_sidebar_new_chat = Nouvelle discussion
ui_sidebar_projects = Projets
ui_sidebar_new = Nouveau
ui_sidebar_history = Historique
ui_sidebar_files = Fichiers

# ── Commun ───────────────────────────────────────────────────────────────────

ui_common_cancel = Annuler
ui_common_delete = Supprimer
ui_modal_delete_title = Confirmer la suppression

# ── Projets ──────────────────────────────────────────────────────────────────

ui_projects_new_title = Créer un nouveau projet
ui_projects_name_label = Nom du projet
ui_projects_create = Créer

# ── Fichiers ─────────────────────────────────────────────────────────────────

ui_file_status_ready = prêt
ui_file_status_processing = en traitement
ui_file_status_uploaded = en file d'attente
ui_file_status_failed = échec
ui_files_retry_tooltip = Relancer le traitement
ui_files_remove_tooltip = Annuler / retirer
ui_files_download_tooltip = Télécharger
ui_files_empty_project = Aucun fichier téléversé pour ce projet.
ui_files_delete_confirm_text = Voulez-vous vraiment supprimer ce fichier ?

# ── Initialisation ───────────────────────────────────────────────────────────

ui_init_title = Préparation de Sage
ui_init_subtitle = Lancement des modèles dont Sage a besoin avant de pouvoir discuter.
ui_init_waiting = En attente de la réponse du service de modèles…
ui_init_status_running = En cours
ui_init_status_starting = Démarrage…
ui_init_status_queued = En file d'attente
ui_init_status_failed = Échec
ui_init_status_unknown = Connexion…
ui_init_embedding_tag = (embedding)

# ── Codes d'erreur API ───────────────────────────────────────────────────────

api_error_internal = Une erreur s'est produite. Veuillez réessayer.
api_error_invalid_value = Une valeur de la requête ne peut pas être enregistrée : elle est trop longue ou contient un caractère non autorisé.
api_error_instance_not_found = Instance de modèle introuvable
api_error_budget_user = Votre budget de jetons du mois est épuisé
api_error_budget_profile = Le budget de jetons de ce profil d'assistant est épuisé pour ce mois
api_error_budget_unavailable = La consommation n'a pas pu être comparée au budget de jetons ; réessayez plus tard
api_error_embedding_model_chat = Le modèle sélectionné est un modèle d'embedding et ne peut pas être utilisé pour discuter
api_error_switchboard_unavailable = Le service de modèles est indisponible
api_error_stream_failed = Impossible de démarrer le flux de discussion
api_error_regenerate_non_assistant = Seuls les messages de l'assistant peuvent être régénérés
api_error_no_parent_message = Le message n'a pas de parent à partir duquel régénérer
api_error_parent_not_found = Message parent introuvable
api_error_no_models_available = Aucun modèle d'IA disponible pour la régénération
api_error_metrics_not_found = Aucune métrique trouvée pour ce profil
api_error_costs_not_found = Aucun coût trouvé pour cet utilisateur
api_error_missing_conversation_id = Identifiant de conversation manquant
api_error_conversation_create_failed = Impossible de démarrer la conversation
api_error_conversation_not_found = Conversation introuvable
api_error_project_not_found = Projet introuvable
api_error_file_not_found = Fichier introuvable
api_error_file_content_not_found = Contenu du fichier introuvable
api_error_file_scope_required = Vous devez indiquer exactement une conversation ou un projet
api_error_missing_file_name = Nom de fichier manquant
api_error_unsupported_file_type = Type de fichier non pris en charge. Autorisés : images (png, jpg, webp, gif), pdf, txt, csv, md, html, json, yaml, toml, xml et fichiers de code source courants
api_error_image_not_processable = Les images ne sont pas indexées pour la recherche ; elles sont envoyées directement au modèle avec votre message
api_error_file_too_large = Le fichier dépasse la taille maximale autorisée
api_error_file_empty = Le fichier est vide
api_error_file_limit_reached = Limite de fichiers atteinte pour cette conversation/ce projet
api_error_file_already_processing = Le fichier est déjà en cours de traitement
api_error_postgres_required = Le stockage de fichiers nécessite une base de données Postgres

# ── Connexion ────────────────────────────────────────────────────────────────

ui_login_sign_in = Connexion
ui_login_username = Nom d'utilisateur
ui_login_password = Mot de passe
ui_login_submit = Se connecter
ui_login_invalid_credentials = Identifiants non valides
ui_logout = Se déconnecter
ui_profile_edit = Modifier le profil
ui_user_menu = Menu utilisateur
ui_menu_open = Ouvrir le menu
ui_menu_close = Fermer le menu
ui_theme_toggle = Changer de thème
ui_close = Fermer
ui_cancel = Annuler
ui_dashboard_button = Tableau des services
ui_nav_chat = Discussion
ui_chat_history = Conversations
ui_theme_mode = Mode
ui_theme_light = Clair
ui_theme_dark = Sombre
ui_theme_palette = Couleur
ui_palette_green = Vert
ui_palette_teal = Sarcelle
ui_palette_blue = Bleu
ui_palette_purple = Violet
ui_palette_rose = Rose
ui_palette_orange = Orange

# ── Browser client ───────────────────────────────────────────────────────────

ui_loading = Chargement…
ui_not_found = Il n’y a rien ici.
ui_session_ended = Votre session est terminée.
ui_sign_in = Se connecter
ui_chat_error_empty = Écrivez d’abord un message.
ui_chat_stream_lost = La connexion à la réponse a été perdue.
ui_projects_error_name = Un projet a besoin d’un nom (120 caractères au plus).
api_error_empty_message = Le message est vide
api_error_message_not_found = Message introuvable
api_error_edit_non_user = Seuls vos propres messages peuvent être modifiés
api_error_project_name = Un projet a besoin d’un nom (120 caractères au plus)

ui_common_rename = Renommer
ui_common_save = Enregistrer
ui_sidebar_conversation_menu = Options du chat
ui_sidebar_search_placeholder = Rechercher des chats…
ui_sidebar_search_none = Aucun chat trouvé
ui_sidebar_age_today = Aujourd'hui
ui_sidebar_age_yesterday = Hier
ui_sidebar_age_week = 7 derniers jours
ui_sidebar_age_month = 30 derniers jours
ui_sidebar_age_older = Plus ancien
ui_chat_rename_title = Renommer le chat
ui_chat_rename_label = Titre
api_error_empty_title = Le titre est vide

ui_instructions_open = Instructions personnalisées
ui_instructions_project_open = Instructions du projet
ui_project_delete_open = Supprimer le projet
ui_project_delete_confirm_text = Cela supprime le projet avec toutes ses conversations et tous ses fichiers. Action irréversible. Supprimer ce projet ?
ui_instructions_title = Instructions personnalisées
ui_instructions_project_title = Instructions du projet
ui_instructions_help = Que doit savoir Sage sur vous, et comment doit-il répondre ? Cela vaut pour toutes vos conversations.
ui_instructions_project_help = Comment Sage doit-il travailler dans les conversations de ce projet ? Cela s'ajoute à vos instructions et l'emporte en cas de différence.
ui_instructions_placeholder = Par exemple : Je suis développeur Rust. Réponses courtes, le code d'abord.

ui_export_menu = Exporter
ui_export_markdown = Télécharger en Markdown
ui_export_json = Télécharger en JSON
ui_export_pdf = Enregistrer en PDF (imprimer)
ui_export_attached = Joint
ui_export_exported = Exporté

ui_canvas_open = Ouvrir
ui_canvas_open_preview = Ouvrir l'aperçu
ui_canvas_preview = Aperçu
ui_canvas_code = Code
ui_canvas_close = Fermer
ui_canvas_version = Version
ui_canvas_previous = Version précédente
ui_canvas_next = Version suivante
ui_canvas_download = Télécharger
ui_canvas_use = Utiliser dans le chat
ui_canvas_quote = Voici ma version actuelle :

ui_common_close = Fermer
ui_select_row = Sélectionner la ligne
ui_select_all = Tout sélectionner
ui_select_none = Tout désélectionner
ui_select_chats = Sélectionner
ui_select_done = Terminé
ui_chats_delete_selected = Supprimer ({ $count })
ui_chats_delete_many_text = Supprimer { $count } discussions ? Cette action est irréversible.
ui_share_open = Partager
ui_share_title = Partager cette discussion
ui_share_help = Toute personne disposant du lien peut lire une copie de cette discussion dans son état actuel. Les messages suivants n’y figurent qu’après mise à jour du lien. Les fichiers, les sources et vos instructions ne sont jamais partagés.
ui_share_copy = Copier le lien
ui_share_snapshot = Copie partagée du
ui_share_update = Mettre le lien à jour
ui_share_stop = Arrêter le partage
ui_share_create = Créer un lien
ui_links_open = Liens partagés
ui_links_title = Liens partagés
ui_links_help = Discussions partagées par lien. Un lien arrêté cesse de fonctionner immédiatement.
ui_links_empty = Vous n’avez partagé aucune discussion.
ui_links_stop_selected = Arrêter la sélection ({ $count })
ui_memory_open = Mémoire
ui_memory_title = Mémoire
ui_memory_help = Ce que Sage retient de vous et utilise dans chaque discussion. Vous pouvez tout ajouter ou faire oublier.
ui_memory_loading = Chargement...
ui_memory_switch = Apprendre de mes discussions et utiliser ce que j’ai dit à Sage
ui_memory_empty = Rien n’est encore retenu.
ui_memory_placeholder = Quelque chose à retenir, p. ex. J’écris du Rust et j’habite à Gdansk
ui_memory_add = Ajouter
ui_memory_forget = Oublier
ui_memory_forget_selected = Oublier la sélection ({ $count })
ui_memory_forget_all = Tout oublier
api_error_nothing_to_share = Il n’y a encore rien à partager
api_error_empty_memory = Écrivez quelque chose à retenir
api_error_memory_known = Sage s’en souvient déjà
