use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_USER: &str = "user";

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
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl User {
    /// Returns `true` when this user holds the administrator role.
    pub fn is_admin(&self) -> bool {
        self.role == ROLE_ADMIN
    }

    /// Returns `true` when this account has been disabled by an administrator.
    pub fn is_disabled(&self) -> bool {
        self.disabled_at.is_some()
    }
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
