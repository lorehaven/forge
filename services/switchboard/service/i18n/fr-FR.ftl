# required
header_label = Switchboard
footer_label = © 2026 Paweł Walus — Order of Devs
locale_label = Langue
theme_label = Thème

# ── Accueil ──────────────────────────────────────────────────────────────────

ui_header_home = Switchboard
ui_home_button = Accueil
ui_home_title = Services
ui_home_no_services = Aucun service n'est actuellement activé.
ui_home_group_services = Services disponibles

ui_service_models_dashboard_title = Registre des modèles d'IA
ui_service_models_dashboard_desc = Parcourir les modèles disponibles.

ui_service_inference_management_title = Inférence
ui_service_inference_management_desc = Gérer les serveurs de modèles (bellows, vLLM) en cours et en lancer de nouveaux.

# ── Tableau de bord des modèles ──────────────────────────────────────────────

ui_common_cancel = Annuler
ui_header_dashboard = Tableau de bord
ui_header_models = Modèles
ui_models_search_placeholder = Rechercher des modèles...
ui_models_gpu_total = Total :
ui_models_gpu_free = Libre :
ui_models_sort_name_asc = nom ▴
ui_models_sort_name_desc = nom ▾
ui_models_sort_params_asc = paramètres ▴
ui_models_sort_params_desc = paramètres ▾
ui_models_sort_vram_asc = vram ▴
ui_models_sort_vram_desc = vram ▾
ui_models_tab_all = Tous
ui_models_tab_hf = HF
ui_models_tab_gguf = GGUF
ui_models_filter_all_quants = toutes les quantifications
ui_models_filter_all_contexts = tous les contextes
ui_models_filter_vllm_only = vLLM uniquement
ui_header_inference = Inférence
ui_inference_launch_new = Lancer une instance
ui_inference_running_instances = Instances en cours
ui_inference_launch_modal_title = Lancer une instance
ui_inference_form_model = Modèle
ui_inference_form_host = Hôte
ui_inference_form_port = Port
ui_inference_form_namespace = Espace de noms
ui_inference_form_quant = Quantification
ui_inference_form_dtype = Dtype
ui_inference_form_device = Périphérique
ui_inference_form_engine = Moteur
ui_inference_form_limit_mm = Limite multimodale
ui_inference_form_max_len = Longueur max. du modèle
ui_inference_form_gpu_util = Utilisation mémoire GPU
ui_inference_form_prefix_caching = Activer le cache de préfixes
ui_inference_form_task = Tâche
ui_inference_form_tool_calling = Appels d'outils
ui_inference_launch_confirm = Lancer
ui_models_card_delete_tooltip = Supprimer le modèle
ui_models_card_params = Paramètres
ui_models_card_context = Contexte
ui_models_card_quant = Quant
ui_models_card_layers = Couches
ui_models_card_hidden = Caché
ui_models_card_fits_yes = Compatible : OUI
ui_models_card_fits_no = Compatible : NON
ui_models_card_best = Meilleur
ui_models_card_minimum = Minimum
ui_models_card_vram = VRAM
ui_models_card_margin = Marge
ui_models_card_estimate_btn = Estimations
ui_models_modal_estimates_title = Estimations
ui_models_modal_estimates_filter_all = Toutes
ui_models_modal_estimates_filter_fits = Compatible
ui_models_modal_estimates_filter_nofit = Incompatible
ui_models_modal_estimates_filter_all_contexts = Tous les contextes
ui_models_modal_estimates_filter_all_quants = Toutes les quantifications
ui_models_modal_delete_title = Confirmer la suppression
ui_models_modal_delete_text = Voulez-vous vraiment supprimer physiquement ce modèle du disque ?
ui_models_modal_delete_confirm = Supprimer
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

# ── Modèles (fragments dynamiques) ───────────────────────────────────────────

ui_gpu_unavailable = GPU : n/d
ui_models_card_no_estimates = Aucune estimation

# ── Gestion Inference ─────────────────────────────────────────────────────────────

ui_inference_launch_modal_subtitle = Configurez un point de terminaison, le budget mémoire et une quantification optionnelle à l'exécution.
ui_inference_form_select_model = -- sélectionner un modèle --
ui_inference_no_instances = Aucune instance en cours
ui_inference_stop_tooltip = Arrêter l'instance
ui_inference_stop_modal_title = Arrêter l'instance
ui_inference_stop_modal_text = Voulez-vous vraiment arrêter cette instance ?
ui_inference_stop_modal_confirm = Arrêter l'instance
ui_inference_unknown_model = Modèle inconnu
ui_inference_meta_id = ID
ui_inference_meta_namespace = Espace de noms
ui_inference_meta_endpoint = Point de terminaison
ui_inference_meta_status = État
ui_inference_meta_started = Démarré
ui_inference_meta_gpu_util = Utilisation GPU
ui_inference_meta_device = Périphérique
ui_inference_device_gpu = GPU
ui_inference_device_cpu = CPU
ui_inference_status_running = en cours
ui_inference_status_starting = démarrage
ui_inference_status_pending = en attente
ui_inference_status_failed = en échec
ui_inference_status_terminating = arrêt en cours

ui_inference_fit_select_model = Sélectionnez un modèle pour estimer la VRAM requise.
ui_inference_fit_no_estimate = Aucune estimation correspondante disponible.
ui_inference_fit_wont_fit_budget = Ne tiendra pas : le modèle nécessite ~{ $model } Go pour la longueur maximale sélectionnée, mais l'utilisation mémoire GPU n'autorise que { $budget } Go
ui_inference_fit_wont_fit_free = Ne tient pas actuellement : le serveur réservera ~{ $required } Go, mais seulement { $free } Go sont libres
ui_inference_fit_tight = Ajustement serré : le modèle nécessite ~{ $model } Go et le serveur réservera ~{ $required } Go, laissant { $remaining } Go libres
ui_inference_fit_ok = Devrait tenir : le modèle nécessite ~{ $model } Go et le serveur réservera ~{ $required } Go
ui_inference_fit_note_cpu = Exécution sur CPU - l'ajustement de la VRAM GPU n'est pas évalué. Nécessite une version de vLLM compatible CPU.

# ── Codes d'erreur API ───────────────────────────────────────────────────────

api_error_model_name_empty = Le nom du modèle ne peut pas être vide
api_error_instance_launch_failed = Échec du lancement de l'instance
api_error_instance_stop_failed = Échec de l'arrêt de l'instance
api_error_instance_list_failed = Échec de la récupération des instances
api_error_instance_not_found = Instance introuvable
api_error_invalid_model_path = Chemin de modèle non valide
api_error_model_not_found = Modèle introuvable sur le disque
api_error_model_delete_failed = Échec de la suppression du modèle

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
ui_not_found = Il n'y a rien ici.
ui_session_ended = Votre session a expiré.
ui_models_empty = Aucun modèle ne correspond.
ui_gpu_label = GPU :
