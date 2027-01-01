//! Who a child of this program is to be: the groups, the group and the user
//! it takes on between the fork and the program it becomes.

use std::ffi::CString;

/// Someone's identity, looked up before the fork. (Their groups were asked
/// for in the child, by `initgroups`: that reads files and the system's
/// name services, with memory and locks another thread of this program may
/// have held when it was forked, and the child then waits without an end.)
pub struct Identity {
    uid: libc::uid_t,
    gid: libc::gid_t,
    groups: Vec<libc::gid_t>,
}

impl Identity {
    pub fn of(name: &str, uid: libc::uid_t, gid: libc::gid_t) -> std::io::Result<Self> {
        let name = CString::new(name).map_err(std::io::Error::other)?;
        let mut groups: Vec<libc::gid_t> = vec![0; 64];
        loop {
            let mut count = libc::c_int::try_from(groups.len()).map_err(std::io::Error::other)?;
            // SAFETY: the name ends, and the list has room for as many as
            // `count` says; it says afterwards how many there are.
            let done =
                unsafe { libc::getgrouplist(name.as_ptr(), gid, groups.as_mut_ptr(), &mut count) };
            let there = usize::try_from(count).unwrap_or(0);
            if done >= 0 {
                groups.truncate(there);
                return Ok(Self { uid, gid, groups });
            }
            // (More than there was room for. The system knows no more than
            // 65536 of one person.)
            if groups.len() > 65_536 {
                return Err(std::io::Error::other("no end of groups"));
            }
            groups.resize(there.max(groups.len() * 2), 0);
        }
    }

    /// Be them, in the child: the groups first, while that is still
    /// allowed. Three calls into the system and nothing else, so that it
    /// may be done between fork and exec.
    pub fn take_on(&self) -> std::io::Result<()> {
        // SAFETY: the list is as long as is said.
        let done = unsafe {
            libc::setgroups(self.groups.len(), self.groups.as_ptr()) == 0
                && libc::setgid(self.gid) == 0
                && libc::setuid(self.uid) == 0
        };
        if done {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_groups_are_those_the_system_names() {
        // SAFETY: asks who runs this.
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        let Some(user) = users::get_user_by_uid(uid) else {
            return;
        };
        let name = user.name().to_string_lossy().to_string();
        let who = Identity::of(&name, uid, gid).expect("an identity");
        let said = std::process::Command::new("id")
            .args(["-G", &name])
            .output()
            .expect("id");
        let mut said: Vec<u32> = String::from_utf8_lossy(&said.stdout)
            .split_whitespace()
            .filter_map(|one| one.parse().ok())
            .collect();
        let mut groups = who.groups.clone();
        groups.sort_unstable();
        groups.dedup();
        said.sort_unstable();
        said.dedup();
        assert_eq!(groups, said);
        assert!(Identity::of("no\0body", uid, gid).is_err());
    }
}
