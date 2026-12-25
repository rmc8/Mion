use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_MANAGER: &str = "manager";
pub const ROLE_USER: &str = "user";
pub const ROLE_GUEST: &str = "guest";
pub const ROLES: [&str; 4] = [ROLE_ADMIN, ROLE_MANAGER, ROLE_USER, ROLE_GUEST];

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub role: String,
    pub disabled_at: Option<Timestamp>,
    #[serde(skip)]
    pub totp_secret: Option<String>,
    pub totp_enabled_at: Option<Timestamp>,
    #[serde(skip)]
    pub totp_recovery_codes: Option<String>,
    #[serde(skip)]
    pub totp_last_used_step: Option<i64>,
    pub avatar: Option<String>,
    #[serde(skip)]
    pub oidc_sub: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl User {
    /// Returns `true` when this user holds the administrator role.
    pub fn is_admin(&self) -> bool {
        self.role == ROLE_ADMIN
    }

    /// Returns `true` for administrators and library managers.
    pub fn can_manage_library(&self) -> bool {
        matches!(self.role.as_str(), ROLE_ADMIN | ROLE_MANAGER)
    }

    /// Returns `true` for read-only guest accounts.
    pub fn is_guest(&self) -> bool {
        self.role == ROLE_GUEST
    }

    /// Guests can listen to shared library content but cannot subscribe to new shows.
    pub fn can_subscribe(&self) -> bool {
        !self.is_guest()
    }

    /// Guests cannot download or transcribe media.
    pub fn can_use_media_tools(&self) -> bool {
        !self.is_guest()
    }

    /// Returns `true` when this account has been disabled by an administrator.
    pub fn is_disabled(&self) -> bool {
        self.disabled_at.is_some()
    }
}

pub fn is_valid_role(role: &str) -> bool {
    ROLES.contains(&role)
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
            role: ROLE_USER,
        })
    }

    #[must_use]
    pub fn admin(self) -> Self {
        self.state(|user, _| user.role(ROLE_ADMIN))
    }

    #[must_use]
    pub fn disabled(self) -> Self {
        self.state(|user, _| user.disabled_at(Some(laravel::now())))
    }

    #[must_use]
    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}
