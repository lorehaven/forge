// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports)]

#[path = "unit/account_removal_tests.rs"]
mod account_removal_tests;
#[path = "unit/api_app_tokens_tests.rs"]
mod api_app_tokens_tests;
#[path = "unit/api_auth_tests.rs"]
mod api_auth_tests;
#[path = "unit/api_jwks_tests.rs"]
mod api_jwks_tests;
#[path = "unit/api_oauth_tests.rs"]
mod api_oauth_tests;
#[path = "unit/api_pages_tests.rs"]
mod api_pages_tests;
#[path = "unit/api_phone_tests.rs"]
mod api_phone_tests;
#[path = "unit/api_test_tokens_tests.rs"]
mod api_test_tokens_tests;
#[path = "unit/api_users_tests.rs"]
mod api_users_tests;
#[path = "unit/audit_tests.rs"]
mod audit_tests;
#[path = "unit/bootstrap_tests.rs"]
mod bootstrap_tests;
#[path = "unit/catalog_tests.rs"]
mod catalog_tests;
#[path = "unit/clients_tests.rs"]
mod clients_tests;
#[path = "unit/codes_tests.rs"]
mod codes_tests;
#[path = "unit/crypto_tests.rs"]
mod crypto_tests;
#[path = "unit/directory_tests.rs"]
mod directory_tests;
#[path = "unit/email_change_tests.rs"]
mod email_change_tests;
#[path = "unit/email_live_tests.rs"]
mod email_live_tests;
#[path = "unit/email_mailroom_tests.rs"]
mod email_mailroom_tests;
#[path = "unit/email_tests.rs"]
mod email_tests;
#[path = "unit/icons_tests.rs"]
mod icons_tests;
#[path = "unit/invite_tests.rs"]
mod invite_tests;
#[path = "unit/keys_tests.rs"]
mod keys_tests;
#[path = "unit/link_flow_tests.rs"]
mod link_flow_tests;
#[path = "unit/links_tests.rs"]
mod links_tests;
#[path = "unit/mfa_tests.rs"]
mod mfa_tests;
#[path = "unit/notices_tests.rs"]
mod notices_tests;
#[path = "unit/notify_tests.rs"]
mod notify_tests;
#[path = "unit/phone_tests.rs"]
mod phone_tests;
#[path = "unit/ratelimit_tests.rs"]
mod ratelimit_tests;
#[path = "unit/realm_tests.rs"]
mod realm_tests;
#[path = "unit/services_tests.rs"]
mod services_tests;
#[path = "unit/tokens_tests.rs"]
mod tokens_tests;
#[path = "unit/ui_client_tests.rs"]
mod ui_client_tests;
#[path = "unit/ui_mod_tests.rs"]
mod ui_mod_tests;
#[path = "unit/ui_pages_account_tests.rs"]
mod ui_pages_account_tests;
#[path = "unit/ui_pages_admin_tests.rs"]
mod ui_pages_admin_tests;
#[path = "unit/ui_pages_auth_tests.rs"]
mod ui_pages_auth_tests;
#[path = "unit/ui_pages_register_tests.rs"]
mod ui_pages_register_tests;
#[path = "unit/ui_pages_resend_tests.rs"]
mod ui_pages_resend_tests;
#[path = "unit/ui_pages_reset_tests.rs"]
mod ui_pages_reset_tests;
#[path = "unit/unsubscribe_tests.rs"]
mod unsubscribe_tests;
#[path = "unit/username_tests.rs"]
mod username_tests;

quench_test::main!();
