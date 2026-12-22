//! What the page API says. The service builds these from the realm; the client reads them.

use quench_serde::{Deserialize, Serialize};

/// A card on the services dashboard: one service this deployment offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceCard {
    pub url: String,
    /// `ui_service_<name>_title` / `_desc`: translations, when a locale has them.
    pub title_key: String,
    pub desc_key: String,
    /// Shown when no translation applies.
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    /// `home-card-<name>`.
    pub card_class: String,
}

impl ServiceCard {
    /// The service's short name (`conveyor`), from its card class (`home-card-conveyor`).
    #[must_use]
    pub fn slug(&self) -> &str {
        self.card_class
            .strip_prefix("home-card-")
            .unwrap_or(&self.card_class)
    }
}

/// The dashboard: the services the person's deployment offers, and whether the realm's own section is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dashboard {
    /// Whether the person is an administrator (the user list is offered).
    pub admin: bool,
    pub services: Vec<ServiceCard>,
}

/// One kind of service notification and whether the person wants it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    pub id: String,
    pub service: String,
    /// Translation key of the kind's name.
    pub label_key: String,
    pub wanted: bool,
}

/// The person's own account page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the service's JSON answer: independent facts about the account (avatar, verified, MFA, notice address)"
)]
pub struct Account {
    pub username: String,
    #[serde(default)]
    pub display_name: Option<String>,
    /// A pasted picture address; never the bytes of an uploaded one.
    #[serde(default)]
    pub avatar_url: Option<String>,
    /// Whether there is a picture at all (pasted or uploaded).
    pub has_avatar: bool,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub preferred_locale: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    pub email_verified: bool,
    pub mfa_enabled: bool,
    /// Translation key of what the person has to do about a required second factor, if anything.
    #[serde(default)]
    pub mfa_notice: Option<String>,
    /// Whether a confirmed address exists for notices to go to.
    pub has_notice_address: bool,
    pub timezones: Vec<String>,
    pub locales: Vec<String>,
    pub subscriptions: Vec<Subscription>,
}

/// The secret and code for enrolling an authenticator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MfaEnrollment {
    pub secret: String,
    pub uri: String,
    /// The provisioning URI as a scannable image (`data:` URI), when one could be drawn.
    #[serde(default)]
    pub qr: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MfaEnrollRequest {
    pub secret: String,
    pub code: String,
}

/// A service and the actions held on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub service: String,
    pub actions: Vec<String>,
}

/// One line of the user list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminUserRow {
    pub username: String,
    pub roles: Vec<String>,
    /// A role grants everything.
    pub wildcard: bool,
    pub grants: Vec<Grant>,
}

/// The user list, and what the person may do with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminUsers {
    pub actor: String,
    /// Whether the person is a literal administrator (may pick roles).
    pub admin: bool,
    pub can_create: bool,
    pub users: Vec<AdminUserRow>,
}

/// A phone sign-in the screen has asked for: what it shows, and what it keeps to collect the session with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneChallenge {
    pub id: String,
    /// Never shown, never in the QR code: only the screen that asked can collect with it.
    pub poll_secret: String,
    /// The two digits the person types on the phone.
    pub number: String,
    pub expires_in: u64,
    pub link: String,
    /// The link as a scannable image (`data:` URI); empty when none could be drawn.
    #[serde(default)]
    pub qr: String,
}

/// What collecting a phone sign-in answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneCollect {
    pub id: String,
    pub poll_secret: String,
    /// Where to go after signing in (the service checks it again).
    #[serde(default)]
    pub redirect: Option<String>,
}

/// A phone the person has set up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneDevice {
    pub id: String,
    pub name: String,
    pub revoked: bool,
}

/// Asking for the code that adds a phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneEnrolRequest {
    pub name: String,
    pub password: String,
}

/// The one-time code that adds a phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneEnrolCode {
    pub code: String,
    pub expires_in: u64,
    pub link: String,
    #[serde(default)]
    pub qr: String,
}

/// One administrative action, as the audit log page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub at: String,
    pub actor: String,
    /// `user-create`, `permissions-replace`, `signing-keys-rotate`...
    pub action: String,
    /// The user acted on; empty for the realm as a whole.
    pub target: String,
    pub detail: String,
}

/// The audit log, newest first, and the name it was narrowed to (empty for everything).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditLog {
    pub name: String,
    pub entries: Vec<AuditEntry>,
}

/// A service of the permission catalog and the actions that can be granted on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogService {
    pub name: String,
    pub label: String,
    pub actions: Vec<String>,
    /// What a grant can name instead of the whole service (`storage`, `project`, `target`): the `<type>` of
    /// `<type>:<id>:<action>`. Empty for a service that has only plain grants.
    #[serde(default)]
    pub resource_types: Vec<String>,
}

/// One thing a scoped grant can name: a storage, a project, a target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceChoice {
    /// What goes into the grant (`storage:<id>:read`).
    pub id: String,
    /// What the person reads.
    pub label: String,
}

/// The resources of one scoped type, as the service itself lists them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceKind {
    pub service: String,
    pub resource_type: String,
    pub items: Vec<ResourceChoice>,
    /// Why there is no list, when the service could not be asked. The page says so and keeps the grants already held.
    #[serde(default)]
    pub error: Option<String>,
}

/// One user as the administrator sees them, with what the viewer may do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the service's JSON answer: independent account states and what the viewer may do, each on its own"
)]
pub struct AdminUser {
    pub username: String,
    /// `user`, `admin` or `service`: the most privileged role held.
    pub role: String,
    pub wildcard: bool,
    pub held: Vec<Grant>,
    #[serde(default)]
    pub email: Option<String>,
    pub email_verified: bool,
    pub disabled: bool,
    pub locked: bool,
    pub mfa_enabled: bool,
    /// How many phones can sign this person in.
    #[serde(default)]
    pub phones: u32,
    /// `2026-10-29 10:00 UTC`.
    pub created_at: String,
    #[serde(default)]
    pub last_login_at: Option<String>,
    /// Whether this is the viewer's own account (no self-disable, no self-delete).
    pub is_self: bool,
    pub viewer_admin: bool,
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_manage_permissions: bool,
    pub services: Vec<CatalogService>,
    pub templates: Vec<String>,
    /// What the scoped grants can name, for a viewer who may change permissions; empty otherwise.
    #[serde(default)]
    pub resources: Vec<ResourceKind>,
}

/// The new address a confirmation link would set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmEmail {
    pub new_email: String,
}

/// The kind of notification an unsubscribe link ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsubscribeInfo {
    pub label_key: String,
}
