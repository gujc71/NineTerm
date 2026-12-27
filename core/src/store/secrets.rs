//! Windows 자격 증명 관리자. 비밀번호, 키 암호, AI API 키는 여기에만 저장한다.
//!
//! - 비밀 값은 로그와 예외 메시지에 넣지 않는다.
//! - 저장소를 쓸 수 없으면 오류를 돌려준다. 다른 곳(DB, 파일)에 대신 저장하지 않는다.
//! - 이미 저장된 항목을 그대로 읽고 쓸 수 있게 이름 규칙과 형식을 바꾸지 않는다.

use crate::lang::tr;
use std::rc::Rc;

pub const SERVICE: &str = "nineTerm";

/// 저장소를 쓸 수 없다. 자세한 원인은 비밀이 섞일 수 있어 담지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

/// 사용자에게 보여 줄 수 있는 메시지만 담는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretStoreError(pub &'static str);

impl std::fmt::Display for SecretStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

pub trait Backend {
    fn get(&self, user: &str) -> Result<Option<String>, Unavailable>;
    fn set(&self, user: &str, value: &str) -> Result<(), Unavailable>;
    /// 없는 항목을 지워도 성공이다.
    fn delete(&self, user: &str) -> Result<(), Unavailable>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    Passphrase,
}

impl SecretKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SecretKind::Password => "password",
            SecretKind::Passphrase => "passphrase",
        }
    }
}

fn entry(conn_id: i64, kind: SecretKind) -> String {
    format!("connection/{conn_id}/{}", kind.as_str())
}

#[derive(Clone)]
pub struct SecretStore(Rc<dyn Backend>);

impl SecretStore {
    pub fn new(b: Rc<dyn Backend>) -> Self {
        SecretStore(b)
    }

    pub fn get(&self, conn_id: i64, kind: SecretKind) -> Result<Option<String>, SecretStoreError> {
        self.0.get(&entry(conn_id, kind)).map_err(|_| {
            log::warn!("secret store read failed ({})", kind.as_str());
            SecretStoreError(tr("자격 증명 관리자에서 비밀 정보를 읽지 못했습니다.", "Could not read the secret from Credential Manager."))
        })
    }

    pub fn has(&self, conn_id: i64, kind: SecretKind) -> bool {
        matches!(self.get(conn_id, kind), Ok(Some(_)))
    }

    pub fn set(&self, conn_id: i64, kind: SecretKind, value: &str) -> Result<(), SecretStoreError> {
        if value.is_empty() {
            return self.delete(conn_id, kind);
        }
        self.0.set(&entry(conn_id, kind), value).map_err(|_| {
            log::warn!("secret store write failed ({})", kind.as_str());
            SecretStoreError(tr("자격 증명 관리자에 비밀 정보를 저장하지 못했습니다.", "Could not save the secret to Credential Manager."))
        })
    }

    pub fn delete(&self, conn_id: i64, kind: SecretKind) -> Result<(), SecretStoreError> {
        self.0.delete(&entry(conn_id, kind)).map_err(|_| {
            log::warn!("secret store delete failed ({})", kind.as_str());
            SecretStoreError(tr("자격 증명 관리자에서 비밀 정보를 지우지 못했습니다.", "Could not delete the secret from Credential Manager."))
        })
    }

    pub fn delete_all(&self, conn_id: i64) -> Result<(), SecretStoreError> {
        self.delete(conn_id, SecretKind::Password)?;
        self.delete(conn_id, SecretKind::Passphrase)
    }
}

/// AI 제공사 API 키. 접속 비밀과 같은 서비스에 다른 항목 이름으로 둔다.
#[derive(Clone)]
pub struct AiKeyStore(Rc<dyn Backend>);

impl AiKeyStore {
    pub fn new(b: Rc<dyn Backend>) -> Self {
        AiKeyStore(b)
    }

    fn entry(provider: &str) -> String {
        format!("ai/{provider}/api_key")
    }

    pub fn get(&self, provider: &str) -> Result<Option<String>, SecretStoreError> {
        self.0.get(&Self::entry(provider)).map_err(|_| {
            log::warn!("ai key read failed");
            SecretStoreError(tr("자격 증명 관리자에서 API 키를 읽지 못했습니다.", "Could not read the API key from Credential Manager."))
        })
    }

    pub fn has(&self, provider: &str) -> bool {
        matches!(self.get(provider), Ok(Some(k)) if !k.is_empty())
    }

    pub fn set(&self, provider: &str, value: &str) -> Result<(), SecretStoreError> {
        if value.is_empty() {
            return self.delete(provider);
        }
        self.0.set(&Self::entry(provider), value).map_err(|_| {
            log::warn!("ai key write failed");
            SecretStoreError(tr("자격 증명 관리자에 API 키를 저장하지 못했습니다.", "Could not save the API key to Credential Manager."))
        })
    }

    pub fn delete(&self, provider: &str) -> Result<(), SecretStoreError> {
        self.0.delete(&Self::entry(provider)).map_err(|_| {
            log::warn!("ai key delete failed");
            SecretStoreError(tr("자격 증명 관리자에서 API 키를 지우지 못했습니다.", "Could not delete the API key from Credential Manager."))
        })
    }
}

// ---------------------------------------------------------------- Windows 자격 증명 관리자

/// 이름 규칙: 항목 이름은 서비스 이름이고, 같은 서비스에 사용자가 여럿이면
/// 이전 항목을 `사용자@서비스` 이름으로 옮긴 뒤 새 항목을 서비스 이름에 쓴다.
pub struct WinVault {
    service: String,
}

struct Cred {
    user: String,
    value: String,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

impl WinVault {
    pub fn new(service: &str) -> Self {
        WinVault { service: service.to_string() }
    }

    fn compound(&self, user: &str) -> String {
        format!("{user}@{}", self.service)
    }

    fn read(target: &str) -> Result<Option<Cred>, Unavailable> {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
        use windows_sys::Win32::Security::Credentials::{CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC};
        let t = wide(target);
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        unsafe {
            if CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) == 0 {
                return if GetLastError() == ERROR_NOT_FOUND { Ok(None) } else { Err(Unavailable) };
            }
            let c = &*p;
            let mut user = String::new();
            if !c.UserName.is_null() {
                let n = (0..).take_while(|&i| *c.UserName.add(i) != 0).count();
                user = String::from_utf16_lossy(std::slice::from_raw_parts(c.UserName, n));
            }
            let blob = if c.CredentialBlob.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
            };
            CredFree(p as *const _);
            Ok(Some(Cred { user, value: decode_blob(&blob).ok_or(Unavailable)? }))
        }
    }

    fn write(target: &str, user: &str, value: &str) -> Result<(), Unavailable> {
        use windows_sys::Win32::Security::Credentials::{
            CredWriteW, CREDENTIALW, CRED_PERSIST_ENTERPRISE, CRED_TYPE_GENERIC,
        };
        let (mut t, mut u, mut comment) = (wide(target), wide(user), wide("Stored using python-keyring"));
        let mut blob: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
        unsafe {
            let mut c: CREDENTIALW = std::mem::zeroed();
            c.Type = CRED_TYPE_GENERIC;
            c.TargetName = t.as_mut_ptr();
            c.UserName = u.as_mut_ptr();
            c.Comment = comment.as_mut_ptr();
            c.CredentialBlob = blob.as_mut_ptr();
            c.CredentialBlobSize = blob.len() as u32;
            c.Persist = CRED_PERSIST_ENTERPRISE;
            let ok = CredWriteW(&c, 0);
            blob.fill(0);
            if ok == 0 { Err(Unavailable) } else { Ok(()) }
        }
    }

    fn remove(target: &str) -> Result<(), Unavailable> {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
        use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
        let t = wide(target);
        unsafe {
            if CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) == 0 && GetLastError() != ERROR_NOT_FOUND {
                return Err(Unavailable);
            }
        }
        Ok(())
    }
}

fn decode_blob(blob: &[u8]) -> Option<String> {
    if blob.len() % 2 == 0 {
        let w: Vec<u16> = blob.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        if let Ok(s) = String::from_utf16(&w) {
            return Some(s);
        }
    }
    String::from_utf8(blob.to_vec()).ok()
}

impl Backend for WinVault {
    fn get(&self, user: &str) -> Result<Option<String>, Unavailable> {
        if let Some(c) = Self::read(&self.service)?.filter(|c| c.user == user) {
            return Ok(Some(c.value));
        }
        Ok(Self::read(&self.compound(user))?.filter(|c| c.user == user).map(|c| c.value))
    }

    fn set(&self, user: &str, value: &str) -> Result<(), Unavailable> {
        if let Some(old) = Self::read(&self.service)?.filter(|c| c.user != user) {
            Self::write(&self.compound(&old.user), &old.user, &old.value)?;
        }
        Self::write(&self.service, user, value)?;
        // 예전에 옮겨 둔 같은 사용자의 항목이 남아 있으면 오래된 비밀이 남지 않게 지운다
        Self::remove(&self.compound(user))
    }

    fn delete(&self, user: &str) -> Result<(), Unavailable> {
        for target in [self.service.clone(), self.compound(user)] {
            if Self::read(&target)?.is_some_and(|c| c.user == user) {
                Self::remove(&target)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{BrokenKeyring, MemoryKeyring};

    #[test]
    fn roundtrip_and_delete() {
        let kr = Rc::new(MemoryKeyring::default());
        let s = SecretStore::new(kr.clone());
        s.set(1, SecretKind::Password, "pw").unwrap();
        s.set(1, SecretKind::Passphrase, "pp").unwrap();
        assert_eq!(s.get(1, SecretKind::Password).unwrap().as_deref(), Some("pw"));
        assert!(kr.0.borrow().contains_key("connection/1/password"));
        s.set(1, SecretKind::Password, "").unwrap(); // 빈 값은 삭제
        assert!(!s.has(1, SecretKind::Password) && s.has(1, SecretKind::Passphrase));
        s.delete(1, SecretKind::Password).unwrap(); // 없는 값을 지워도 오류 없음
        s.delete_all(1).unwrap();
        assert!(kr.0.borrow().is_empty());
    }

    #[test]
    fn errors_have_no_value() {
        let s = SecretStore::new(Rc::new(BrokenKeyring));
        let e = s.set(1, SecretKind::Password, "TOPSECRET").unwrap_err();
        assert!(!format!("{e} {e:?}").contains("TOPSECRET"));
        assert!(!s.has(1, SecretKind::Password));
        assert!(!AiKeyStore::new(Rc::new(BrokenKeyring)).has("openai"));
    }

    /// 실제 자격 증명 관리자. 앱의 항목과 섞이지 않는 임의의 서비스 이름을 쓰고 끝나면 지운다.
    #[test]
    fn real_vault_follows_naming_rules() {
        let v = WinVault::new(&format!("nineTerm-test-{}", crate::util::random_hex(6)));
        assert_eq!(v.get("a"), Ok(None));
        v.set("a", "비밀 1").unwrap();
        v.set("b", "two").unwrap();
        assert_eq!(v.get("a").unwrap().as_deref(), Some("비밀 1"));
        assert_eq!(v.get("b").unwrap().as_deref(), Some("two"));
        assert_eq!(WinVault::read(&v.service).unwrap().unwrap().user, "b");
        assert_eq!(WinVault::read(&v.compound("a")).unwrap().unwrap().user, "a");
        v.set("a", "1b").unwrap();
        assert_eq!(v.get("a").unwrap().as_deref(), Some("1b"));
        assert!(WinVault::read(&v.compound("a")).unwrap().is_none());
        v.delete("a").unwrap();
        v.delete("b").unwrap();
        v.delete("b").unwrap();
        assert_eq!((v.get("a"), v.get("b")), (Ok(None), Ok(None)));
    }
}
