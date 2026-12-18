use super::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    NetworkManagement::NetManagement::NetApiBufferFree,
    Networking::{ActiveDirectory::*, Ldap::*},
    Security::Authentication::Identity::{GetUserNameExW, NameCanonical, NameSamCompatible},
};
fn wide(v: &str) -> Vec<u16> {
    v.encode_utf16().chain([0]).collect()
}
fn current(kind: i32) -> Result<String, ()> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    if !unsafe { GetUserNameExW(kind, buf.as_mut_ptr(), &mut len) } {
        return Err(());
    }
    String::from_utf16(&buf[..buf.iter().position(|v| *v == 0).ok_or(())?]).map_err(|_| ())
}
// All callers own the native buffer until after this bounded copy.
unsafe fn string(p: *const u16) -> Option<String> {
    if p.is_null() {
        return None;
    }
    for n in 0..1024 {
        if unsafe { *p.add(n) } == 0 {
            return String::from_utf16(unsafe { std::slice::from_raw_parts(p, n) }).ok();
        }
    }
    None
}
enum One<T> {
    Missing,
    Ambiguous,
    Value(T),
}
struct Link(*mut LDAP);
impl Drop for Link {
    fn drop(&mut self) {
        unsafe {
            ldap_unbind(self.0);
        }
    }
}
struct Page(*mut LDAPMessage);
impl Drop for Page {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                ldap_msgfree(self.0);
            }
        }
    }
}
fn timeout() -> LDAP_TIMEVAL {
    LDAP_TIMEVAL {
        tv_sec: 5,
        tv_usec: 0,
    }
}
fn ok(v: u32) -> Result<(), ()> {
    if v == 0 { Ok(()) } else { Err(()) }
}
impl Link {
    fn open(domain: &str) -> Result<Self, ()> {
        let mut info = null_mut();
        unsafe {
            ok(DsGetDcNameW(
                null(),
                wide(domain).as_ptr(),
                null(),
                null(),
                DS_DIRECTORY_SERVICE_REQUIRED
                    | DS_RETURN_DNS_NAME
                    | DS_IP_REQUIRED
                    | DS_IS_DNS_NAME,
                &mut info,
            ))?;
            if info.is_null() {
                return Err(());
            }
            let host = string((*info).DomainControllerName);
            let found = string((*info).DomainName);
            NetApiBufferFree(info.cast());
            let host = host
                .ok_or(())?
                .trim_start_matches('\\')
                .to_ascii_lowercase();
            if !found.ok_or(())?.eq_ignore_ascii_case(domain)
                || !host.ends_with(&format!(".{domain}"))
                || !dns(&host)
            {
                return Err(());
            }
            let raw = ldap_sslinitW(wide(&host).as_ptr(), 636, 1);
            if raw.is_null() {
                return Err(());
            }
            let conn = Self(raw);
            ok(ldap_set_optionW(
                raw,
                LDAP_OPT_PROTOCOL_VERSION as _,
                std::ptr::from_ref(&3u32).cast(),
            ))?;
            ok(ldap_set_optionW(raw, LDAP_OPT_REFERRALS as _, null()))?;
            ok(ldap_set_optionW(raw, LDAP_OPT_AUTO_RECONNECT as _, null()))?;
            ok(ldap_set_optionW(
                raw,
                LDAP_OPT_SEND_TIMEOUT as _,
                std::ptr::from_ref(&5u32).cast(),
            ))?;
            ok(ldap_connect(raw, &mut timeout()))?;
            let mut referrals = 1u32;
            ok(ldap_get_optionW(
                raw,
                LDAP_OPT_REFERRALS as _,
                std::ptr::from_mut(&mut referrals).cast(),
            ))?;
            let mut secure = 0u32;
            ok(ldap_get_optionW(
                raw,
                LDAP_OPT_SSL as _,
                std::ptr::from_mut(&mut secure).cast(),
            ))?;
            if referrals != 0 || secure == 0 {
                return Err(());
            }
            const NEGOTIATE: u32 = 0x486;
            ok(ldap_bind_sW(raw, null(), null(), NEGOTIATE))?;
            Ok(conn)
        }
    }
    fn one<T>(
        &self,
        base: &str,
        scope: u32,
        filter: &str,
        attrs: &[&str],
        parse: impl Fn(&dyn Fn(&str) -> String) -> T,
    ) -> Result<One<T>, ()> {
        let (mut rows, limited) = self.scan(base, scope, filter, attrs, 2, None, parse)?;
        Ok(if limited || rows.len() > 1 {
            One::Ambiguous
        } else if let Some(v) = rows.pop() {
            One::Value(v)
        } else {
            One::Missing
        })
    }
    fn scan<T>(
        &self,
        base: &str,
        scope: u32,
        filter: &str,
        attrs: &[&str],
        limit: u32,
        cancel: Option<&Query>,
        parse: impl Fn(&dyn Fn(&str) -> String) -> T,
    ) -> Result<(Vec<T>, bool), ()> {
        let keys = attrs.iter().map(|k| wide(k)).collect::<Vec<_>>();
        let names: Vec<_> = keys.iter().map(|x| x.as_ptr()).chain([null()]).collect();
        let mut page = Page(null_mut());
        let ld = self.0;
        unsafe {
            let rc = if let Some(q) = cancel {
                q.charge()?;
                let mut id = 0;
                ok(ldap_search_extW(
                    ld,
                    wide(base).as_ptr(),
                    scope,
                    wide(filter).as_ptr(),
                    names.as_ptr(),
                    0,
                    null(),
                    null(),
                    6,
                    limit,
                    &mut id,
                ))?;
                let started = std::time::Instant::now();
                loop {
                    if q.cancelled() || started.elapsed().as_secs() >= 7 {
                        ldap_abandon(ld, id);
                        return Err(());
                    }
                    let rv = ldap_result(
                        ld,
                        id,
                        1,
                        &LDAP_TIMEVAL {
                            tv_sec: 0,
                            tv_usec: 100000,
                        },
                        &mut page.0,
                    );
                    if rv == u32::MAX {
                        ldap_abandon(ld, id);
                        return Err(());
                    }
                    if rv != 0 {
                        if page.0.is_null() {
                            return Err(());
                        }
                        break ldap_result2error(ld, page.0, 0);
                    }
                }
            } else {
                ldap_search_ext_sW(
                    ld,
                    wide(base).as_ptr(),
                    scope,
                    wide(filter).as_ptr(),
                    names.as_ptr(),
                    0,
                    null(),
                    null(),
                    &mut timeout(),
                    limit,
                    &mut page.0,
                )
            };
            if rc != 4 {
                ok(rc)?
            }
            if page.0.is_null() {
                return Err(());
            }
            let mut rows = Vec::new();
            let mut entry = ldap_first_entry(ld, page.0);
            while !entry.is_null() && rows.len() < limit as usize {
                let read = |attr: &str| {
                    let a = ldap_get_valuesW(ld, entry, wide(attr).as_ptr());
                    if a.is_null() {
                        return String::new();
                    }
                    let value = if ldap_count_valuesW(a.cast()) == 1 {
                        string(*a)
                    } else {
                        None
                    };
                    ldap_value_freeW(a.cast());
                    value
                        .filter(|x| {
                            x.len() <= 1024 && !x.chars().any(|c| {
                                c.is_control()
                                    || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                            })
                        })
                        .unwrap_or_default()
                };
                rows.push(parse(&read));
                entry = ldap_next_entry(ld, entry);
            }
            Ok((rows, rc == 4 || !entry.is_null()))
        }
    }
}
fn dns(s: &str) -> bool {
    s.len() <= 253
        && s.contains('.')
        && s.split('.').all(|v| {
            !v.is_empty()
                && v.len() <= 63
                && !v.starts_with('-')
                && !v.ends_with('-')
                && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
fn confirmed(q: &Query) -> Result<String, ()> {
    let domain = current(NameCanonical)?
        .split_once('/')
        .ok_or(())?
        .0
        .to_ascii_lowercase();
    if !dns(&domain)
        || (!q.realm.is_empty() && q.realm != realm(&domain))
        || (!q.domain.is_empty() && q.domain != domain)
        || (!q.own && q.domain.is_empty())
    {
        return Err(());
    }
    Ok(domain)
}
pub fn resolve(mut q: Query) -> Answer {
    let domain = confirmed(&q)?;
    if q.own {
        q.login = current(NameSamCompatible)?
            .split_once('\\')
            .ok_or(())?
            .1
            .to_owned();
        q.mail.clear()
    }
    if !human_login(&q.login) {
        return Ok((domain, None));
    }
    let link = Link::open(&domain)?;
    let base = domain
        .split('.')
        .map(|x| format!("DC={x}"))
        .collect::<Vec<_>>()
        .join(",");
    for (key, f) in q.filters() {
        let (person, manager) =
            match link.one(&base, LDAP_SCOPE_SUBTREE, &f, &q.attrs(), |get| {
                (
                    q.parse(&key, get),
                    if q.options.manager {
                        get("manager")
                    } else {
                        String::new()
                    },
                )
            })? {
                One::Missing => continue,
                One::Ambiguous => return Ok((domain, None)),
                One::Value(x) => x,
            };
        let Some(mut p) = person else {
            return Ok((domain, None));
        };
        if manager
            .to_ascii_lowercase()
            .ends_with(&format!(",{}", base.to_ascii_lowercase()))
            && manager.to_ascii_lowercase().starts_with("cn=")
            && let Ok(One::Value((name, login))) = link.one(
                &manager,
                LDAP_SCOPE_BASE,
                "(&(objectClass=user)(objectCategory=person))",
                &["displayName", "sAMAccountName"],
                |get| (get("displayName"), get("sAMAccountName")),
            )
            && human_login(&login)
        {
            p.fields.insert(
                "manager".into(),
                if name.is_empty() { login.clone() } else { name },
            );
            p.supervisor = login;
        }
        return Ok((domain, Some(p)));
    }
    Ok((domain, None))
}

// Local access-token SID only. No account lookup or DC discovery for offline restoration.
pub fn token_key() -> Option<String> {
    use windows_sys::Win32::Security::{GetLengthSid, GetTokenInformation, TOKEN_USER, TokenUser};
    let mut buf = [0usize; 128];
    let mut len = 0;
    unsafe {
        if GetTokenInformation(
            (-4isize) as _,
            TokenUser,
            buf.as_mut_ptr().cast(),
            std::mem::size_of_val(&buf) as u32,
            &mut len,
        ) == 0
        {
            return None;
        }
        let sid = (*(buf.as_ptr().cast::<TOKEN_USER>())).User.Sid;
        if sid.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid) as usize);
        use sha2::{Digest, Sha256};
        Some(format!("{:x}", Sha256::digest(bytes)))
    }
}
fn policy(key: &str) -> Option<bool> {
    use windows_sys::Win32::System::Registry::*;
    let mut v = 0u32;
    let mut size = 4;
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(r"SOFTWARE\Policies\MatterFlow").as_ptr(),
            wide(key).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            std::ptr::from_mut(&mut v).cast(),
            &mut size,
        )
    };
    match rc {
        0 => Some(v == 1),
        2 => None,
        _ => Some(false),
    }
}
fn schema_index(link: &Link, q: &Query) -> Result<bool, ()> {
    let (mut bases, limited) = link.scan(
        "",
        LDAP_SCOPE_BASE,
        "(objectClass=*)",
        &["schemaNamingContext"],
        2,
        Some(q),
        |g| g("schemaNamingContext"),
    )?;
    let dn = bases.pop().ok_or(())?;
    if limited
        || !bases.is_empty()
        || !dn
            .to_ascii_lowercase()
            .starts_with("cn=schema,cn=configuration,dc=")
    {
        return Err(());
    }
    let (flags, limited) = link.scan(
        &dn,
        LDAP_SCOPE_ONELEVEL,
        "(&(objectClass=attributeSchema)(lDAPDisplayName=description))",
        &["searchFlags"],
        2,
        Some(q),
        |g| g("searchFlags"),
    )?;
    if limited || flags.len() != 1 {
        return Err(());
    }
    Ok(flags[0].parse::<u32>().map_err(|_| ())? & 1 != 0)
}
pub fn query_directory(q: Query, sel: Select) -> Matches {
    let search = matches!(sel, Select::User(_));
    if q.cancelled() || (search && !policy("AllowDirectorySearch").unwrap_or(true)) {
        return Err(());
    }
    sel.filter(false, q.options.mail).ok_or(())?;
    let domain = confirmed(&q)?;
    if q.cancelled() {
        return Err(());
    }
    let link = Link::open(&domain)?;
    let check = matches!(&sel,Select::User(s) if description_query(s));
    let forced = policy("DirectoryDescriptionIndexed");
    let schema = if check && forced.is_none() {
        Some(
            q.schema
                .unwrap_or_else(|| schema_index(&link, &q).unwrap_or(false)),
        )
    } else {
        None
    };
    let indexed = check && forced.or(schema).unwrap_or(false);
    let slow = check
        && !indexed
        && forced.is_none()
        && q.slow
        && policy("AllowSlowDirectorySearch").unwrap_or(true);
    let f = sel.filter(indexed || slow, q.options.mail).ok_or(())?;
    let base = domain
        .split('.')
        .map(|x| format!("DC={x}"))
        .collect::<Vec<_>>()
        .join(",");
    let attrs = q.attrs();
    let (rows, limited) = link.scan(
        &base,
        LDAP_SCOPE_SUBTREE,
        &f,
        &attrs,
        if search { 10 } else { 7 },
        search.then_some(&q),
        |get| {
            let item = Query {
                login: get("sAMAccountName"),
                options: q.options.clone(),
                alternate: q.alternate,
                ..Default::default()
            };
            item.parse("sAMAccountName", get)
        },
    )?;
    let limited = limited || (search && rows.len() >= 10);
    let mut people = Vec::new();
    for p in rows.into_iter().flatten().filter(|p| sel.accept(p)) {
        if !people
            .iter()
            .any(|v: &Person| v.login.eq_ignore_ascii_case(&p.login))
        {
            people.push(p)
        }
    }
    people.truncate(10);
    Ok(Candidates {
        acquired: 0,
        people,
        limited,
        indexed,
        schema,
        slow,
    })
}
