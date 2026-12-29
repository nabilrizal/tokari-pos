//! Who may do what, and one person allowing another.

use serde::{Deserialize, Serialize};
use tokari_data::{audit, settings, users};

use crate::auth::{Secret, check_pin_format, hash};
use crate::config::to_json;
use crate::{Core, CoreError, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Owner,
    Admin,
    Supervisor,
    /// Looks after the goods and sells nothing.
    Stock,
    Cashier,
}

impl Role {
    pub const ALL: [Role; 5] = [
        Role::Owner,
        Role::Admin,
        Role::Supervisor,
        Role::Stock,
        Role::Cashier,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Supervisor => "supervisor",
            Role::Stock => "stock",
            Role::Cashier => "cashier",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Role::Owner => "Pemilik",
            Role::Admin => "Admin",
            Role::Supervisor => "Supervisor",
            Role::Stock => "Gudang",
            Role::Cashier => "Kasir",
        }
    }

    /// An unknown code gets the fewest rights.
    fn of(code: &str) -> Role {
        Role::ALL
            .into_iter()
            .find(|r| r.code() == code)
            .unwrap_or(Role::Cashier)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Right {
    /// Sell, hold, print, take instalments, and use the drawer for it.
    Sell,
    /// Cancel a sale or take goods back.
    Correct,
    /// Open the drawer without a sale.
    OpenDrawer,
    /// Give discounts above the cashier's limit.
    Discount,
    /// See what goods cost and what they earn.
    SeeCost,
    /// Add products and change them, price included.
    ChangePrice,
    /// Record goods coming in.
    Receive,
    /// Set the stock to what was counted.
    Count,
    /// Buy from suppliers, pay them, and note expenses. All of it shows costs,
    /// so it goes to those who may see them.
    Purchase,
    /// See and export turnover.
    Reports,
    /// See running and past shifts of everyone.
    CashReports,
    /// Set how much a customer may owe, and erase customers.
    Credit,
    /// Users, settings, and restoring a backup.
    Manage,
}

/// What the owner may switch on for others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Access {
    pub admin_cost: bool,
    pub admin_reports: bool,
    pub supervisor_cost: bool,
    pub supervisor_price: bool,
}

impl Access {
    pub fn allows(&self, role: Role, right: Right) -> bool {
        use Right::*;
        match role {
            Role::Owner => true,
            Role::Admin => match right {
                SeeCost | Purchase => self.admin_cost,
                Reports => self.admin_reports,
                _ => true,
            },
            Role::Supervisor => match right {
                SeeCost | Purchase => self.supervisor_cost,
                ChangePrice => self.supervisor_price,
                Reports | Manage => false,
                _ => true,
            },
            Role::Stock => right == Receive,
            Role::Cashier => right == Sell,
        }
    }
}

/// Someone else's leave for one right, given with their PIN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Grant {
    right: Right,
    by: String,
}

impl Session {
    /// Someone else allowed what comes next.
    pub fn has_leave(&self) -> bool {
        self.grant.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserInfo {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub active: bool,
}

fn checked_name(name: &str) -> Result<&str, CoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 50 {
        return Err(CoreError::InvalidInput(
            "Isi nama pengguna, paling banyak 50 huruf.",
        ));
    }
    Ok(name)
}

const OWNERS_ONLY: CoreError =
    CoreError::InvalidInput("Pemilik dan admin hanya bisa diubah oleh pemilik.");

impl Core {
    /// Read each time, so that a change counts at once.
    pub fn role(&self, s: &Session) -> Result<Role, CoreError> {
        Ok(Role::of(&users::get(self.db.read(), &s.user_id)?.role))
    }

    pub fn access(&self) -> Result<Access, CoreError> {
        Ok(self.load_json("access")?.unwrap_or_default())
    }

    pub fn may(&self, s: &Session, right: Right) -> bool {
        !(self.practice && right == Right::Manage)
            && matches!((self.role(s), self.access()), (Ok(role), Ok(a)) if a.allows(role, right))
    }

    /// Refuses what `s` may not do. Returns who allowed it, if someone else had to.
    pub(crate) fn allow(&self, s: &Session, right: Right) -> Result<Option<String>, CoreError> {
        if right == Right::Manage {
            self.not_in_practice()?;
        }
        if self.access()?.allows(self.role(s)?, right) {
            return Ok(None);
        }
        match &s.grant {
            Some(grant) if grant.right == right => Ok(Some(grant.by.clone())),
            _ => Err(CoreError::NeedsApproval(right)),
        }
    }

    /// Those who have `right`, as `(id, name)`.
    pub fn approvers(&self, right: Right) -> Result<Vec<(String, String)>, CoreError> {
        let access = self.access()?;
        Ok(users::list_active(self.db.read())?
            .into_iter()
            .filter(|u| access.allows(Role::of(&u.role), right))
            .map(|u| (u.id, u.name))
            .collect())
    }

    /// `s` with leave for `right`, for the one action it is passed to next.
    pub fn approve(
        &mut self,
        s: &Session,
        right: Right,
        approver_id: &str,
        pin: &str,
    ) -> Result<Session, CoreError> {
        if !self
            .approvers(right)?
            .iter()
            .any(|(id, _)| id == approver_id)
        {
            return Err(CoreError::NeedsApproval(right));
        }
        let approver = self.verify(approver_id, pin, Secret::Pin)?;
        if approver.id == s.user_id {
            return Ok(s.clone());
        }
        let now = self.clock.now();
        let detail = format!("{right:?} untuk {}", s.user_name);
        self.db
            .write(|c| audit::append(c, now, Some(&approver.id), "auth.approved", Some(&detail)))?;
        Ok(Session {
            grant: Some(Grant {
                right,
                by: approver.id,
            }),
            ..s.clone()
        })
    }

    pub fn save_access(&mut self, s: &Session, access: Access) -> Result<(), CoreError> {
        if self.role(s)? != Role::Owner {
            return Err(CoreError::InvalidInput(
                "Hanya pemilik yang bisa mengubah hak ini.",
            ));
        }
        let text = to_json(&access)?;
        let now = self.clock.now();
        self.db.write(|c| {
            settings::set(c, "access", &text)?;
            audit::append(c, now, Some(&s.user_id), "settings.changed", Some(&text))
        })?;
        Ok(())
    }

    /// Everyone, those switched off last.
    pub fn all_users(&self, s: &Session) -> Result<Vec<UserInfo>, CoreError> {
        self.allow(s, Right::Manage)?;
        Ok(users::all(self.db.read())?
            .into_iter()
            .map(|(u, active)| UserInfo {
                role: Role::of(&u.role),
                id: u.id,
                name: u.name,
                active,
            })
            .collect())
    }

    /// Roles `s` may give and take away.
    pub fn roles_for(&self, s: &Session) -> Result<Vec<Role>, CoreError> {
        let owner = self.role(s)? == Role::Owner;
        let senior = |r: &Role| matches!(r, Role::Owner | Role::Admin);
        Ok(Role::ALL
            .into_iter()
            .filter(|r| owner || !senior(r))
            .collect())
    }

    /// The user to change, if `s` may, and whether a last owner would be lost
    /// by taking that role away.
    fn target(&self, s: &Session, id: &str) -> Result<(UserInfo, bool), CoreError> {
        let everyone = self.all_users(s)?;
        let owners = everyone
            .iter()
            .filter(|u| u.active && u.role == Role::Owner)
            .count();
        let user = everyone
            .into_iter()
            .find(|u| u.id == id)
            .ok_or(CoreError::InvalidInput("Pengguna tidak ditemukan."))?;
        if !self.roles_for(s)?.contains(&user.role) {
            return Err(OWNERS_ONLY);
        }
        let last = user.active && user.role == Role::Owner && owners == 1;
        Ok((user, last))
    }

    /// Adds a user, or changes the one with `id`. An empty `pin` keeps theirs.
    pub fn save_user(
        &mut self,
        s: &Session,
        id: Option<&str>,
        name: &str,
        role: Role,
        pin: &str,
    ) -> Result<(), CoreError> {
        self.allow(s, Right::Manage)?;
        let name = checked_name(name)?;
        if !self.roles_for(s)?.contains(&role) {
            return Err(OWNERS_ONLY);
        }
        let twin = |u: &UserInfo| {
            u.active && Some(u.id.as_str()) != id && u.name.to_lowercase() == name.to_lowercase()
        };
        if self.all_users(s)?.iter().any(twin) {
            return Err(CoreError::InvalidInput("Nama itu sudah dipakai."));
        }
        let old = id.map(|id| self.target(s, id)).transpose()?;
        if matches!(&old, Some((_, true)) if role != Role::Owner) {
            return Err(CoreError::InvalidInput(
                "Ini pemilik satu-satunya. Angkat pemilik lain dulu.",
            ));
        }
        let pin_hash = match pin {
            "" if id.is_some() => None,
            _ => {
                check_pin_format(pin)?;
                Some(hash(pin)?)
            }
        };
        let now = self.clock.now();
        self.db.write(|c| {
            let action = match (&old, &pin_hash) {
                (Some((user, _)), _) => {
                    users::update(c, &user.id, name, role.code())?;
                    if let Some(pin_hash) = &pin_hash {
                        users::set_pin(c, &user.id, pin_hash)?;
                        users::set_failures(c, &user.id, 0, None)?;
                    }
                    "user.updated"
                }
                (None, pin_hash) => {
                    let user = users::UserRow {
                        id: uuid::Uuid::now_v7().to_string(),
                        name: name.into(),
                        role: role.code().into(),
                        pin_hash: pin_hash.clone().unwrap_or_default(),
                        recovery_hash: None,
                        failed_count: 0,
                        locked_until: None,
                    };
                    users::insert(c, &user)?;
                    "user.created"
                }
            };
            let was = old.as_ref().map_or(String::new(), |(u, _)| {
                format!("{} {} -> ", u.name, u.role.code())
            });
            let new_pin = if pin_hash.is_some() && old.is_some() {
                " pin"
            } else {
                ""
            };
            let detail = format!("{was}{name} {}{new_pin}", role.code());
            audit::append(c, now, Some(&s.user_id), action, Some(&detail))
        })?;
        Ok(())
    }

    /// Switches a user off, or on again. Their name stays on old notes.
    pub fn set_user_active(
        &mut self,
        s: &Session,
        id: &str,
        active: bool,
    ) -> Result<(), CoreError> {
        let (user, last) = self.target(s, id)?;
        if !active && user.id == s.user_id {
            return Err(CoreError::InvalidInput(
                "Anda sedang masuk dengan pengguna ini.",
            ));
        }
        if !active && last {
            return Err(CoreError::InvalidInput(
                "Ini pemilik satu-satunya. Angkat pemilik lain dulu.",
            ));
        }
        let twin = |u: &UserInfo| {
            u.active && u.id != user.id && u.name.to_lowercase() == user.name.to_lowercase()
        };
        if active && self.all_users(s)?.iter().any(twin) {
            return Err(CoreError::InvalidInput("Nama itu sudah dipakai."));
        }
        let action = match active {
            true => "user.enabled",
            false => "user.disabled",
        };
        let now = self.clock.now();
        self.db.write(|c| {
            users::set_active(c, id, active)?;
            audit::append(c, now, Some(&s.user_id), action, Some(&user.name))
        })?;
        Ok(())
    }
}
