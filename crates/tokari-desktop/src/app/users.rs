//! The screen of users and what they may do.

use tokari_core::{Access, CoreError, Role, Session, UserInfo};

use super::{App, Dialog, Effect, Intent, Screen};

#[derive(Default)]
pub(super) struct Staff {
    list: Vec<UserInfo>,
    /// Past the end while a new one is typed.
    selected: usize,
    roles: Vec<Role>,
    access: Access,
    owner: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserView {
    pub name: String,
    pub role: String,
    pub active: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsersView {
    pub rows: Vec<UserView>,
    pub selected: usize,
    /// The one on the form; empty for a new one.
    pub id: String,
    pub name: String,
    pub active: bool,
    /// Roles that can be given, and the one on the form.
    pub roles: Vec<String>,
    pub role: usize,
    /// Admin cost, admin reports, supervisor cost, supervisor price. Empty for
    /// those who may not change them.
    pub access: Vec<bool>,
}

impl App {
    pub(super) fn load_users(&mut self, s: &Session, keep: Option<&str>) -> Result<(), CoreError> {
        let list = self.core.all_users(s)?;
        let found = keep.and_then(|name| list.iter().position(|u| u.name == name));
        self.staff = Staff {
            selected: found.unwrap_or(0),
            roles: self.core.roles_for(s)?,
            access: self.core.access()?,
            owner: self.core.role(s)? == Role::Owner,
            list,
        };
        self.user_loads += 1;
        Ok(())
    }

    pub(super) fn users_screen(
        &mut self,
        s: &Session,
        intent: Intent,
    ) -> Result<Vec<Effect>, CoreError> {
        let last = self.staff.list.len().saturating_sub(1);
        match intent {
            Intent::Escape | Intent::Back => {
                self.staff = Staff::default();
                self.screen = Screen::Settings;
            }
            Intent::PickUser(index) => {
                self.staff.selected = index.min(last);
                self.user_loads += 1;
            }
            Intent::MoveUser(step) => {
                self.staff.selected = match self.staff.selected > last {
                    true => 0,
                    false => self.staff.selected.saturating_add_signed(step).min(last),
                };
                self.user_loads += 1;
            }
            Intent::NewUser => {
                self.staff.selected = self.staff.list.len();
                self.user_loads += 1;
            }
            Intent::SaveUser {
                id,
                name,
                role,
                pin,
            } => {
                let role = self.staff.roles.get(role).copied();
                let role = role.ok_or(CoreError::InvalidInput("Pilih perannya."))?;
                let id = Some(id).filter(|id| !id.is_empty());
                self.core.save_user(s, id.as_deref(), &name, role, &pin)?;
                // Someone who gave up managing has no business here any more.
                if !self.core.may(s, tokari_core::Right::Manage) {
                    self.screen = Screen::Sale;
                    return Ok(Vec::new());
                }
                self.load_users(s, Some(name.trim()))?;
                self.notice = "Pengguna disimpan.".into();
            }
            Intent::ToggleUser => {
                if let Some(user) = self.staff.list.get(self.staff.selected).cloned() {
                    self.core.set_user_active(s, &user.id, !user.active)?;
                    self.load_users(s, Some(&user.name))?;
                    self.notice = match user.active {
                        true => format!("{} tidak bisa masuk lagi.", user.name),
                        false => format!("{} bisa masuk lagi.", user.name),
                    };
                }
            }
            Intent::ToggleAccess(index) => {
                let mut access = self.staff.access;
                let field = match index {
                    0 => &mut access.admin_cost,
                    1 => &mut access.admin_reports,
                    2 => &mut access.supervisor_cost,
                    _ => &mut access.supervisor_price,
                };
                *field = !*field;
                self.core.save_access(s, access)?;
                self.staff.access = access;
            }
            _ => {}
        }
        self.dialog = Dialog::None;
        Ok(Vec::new())
    }

    pub(super) fn users_view(&self) -> Option<UsersView> {
        if self.screen != Screen::Users {
            return None;
        }
        let staff = &self.staff;
        let a = staff.access;
        let user = staff.list.get(staff.selected);
        let mut roles = staff.roles.clone();
        // Shown as it is, though it cannot be given.
        if let Some(user) = user.filter(|u| !roles.contains(&u.role)) {
            roles.push(user.role);
        }
        let role = user.map_or(Role::Cashier, |u| u.role);
        Some(UsersView {
            rows: staff
                .list
                .iter()
                .map(|u| UserView {
                    name: u.name.clone(),
                    role: u.role.label().into(),
                    active: u.active,
                })
                .collect(),
            selected: staff.selected,
            id: user.map(|u| u.id.clone()).unwrap_or_default(),
            name: user.map(|u| u.name.clone()).unwrap_or_default(),
            active: user.is_none_or(|u| u.active),
            role: roles.iter().position(|r| *r == role).unwrap_or(0),
            roles: roles.iter().map(|r| r.label().into()).collect(),
            access: match staff.owner {
                true => vec![
                    a.admin_cost,
                    a.admin_reports,
                    a.supervisor_cost,
                    a.supervisor_price,
                ],
                false => Vec::new(),
            },
        })
    }
}
