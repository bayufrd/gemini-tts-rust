use std::process::Command;
use thiserror::Error;

use crate::models::{KEYCHAIN_ACCOUNT, KEYCHAIN_SERVICE};

#[derive(Debug, Error)]
pub enum SecretError {
    #[error("Keychain command failed: {0}")]
    Command(String),
    #[error("Invalid API key: {0}")]
    Invalid(String),
}

pub trait SecretStore: Send + Sync {
    fn backend_name(&self) -> &'static str;
    fn save_key(&self, key: &str) -> Result<(), SecretError>;
    fn get_key(&self) -> Result<Option<String>, SecretError>;
    fn delete_key(&self) -> Result<(), SecretError>;
}

pub struct MacKeychainStore {
    service: String,
    account: String,
}

impl Default for MacKeychainStore {
    fn default() -> Self {
        Self::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
    }
}

impl MacKeychainStore {
    pub fn new(service: impl Into<String>, account: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            account: account.into(),
        }
    }
}

impl SecretStore for MacKeychainStore {
    fn backend_name(&self) -> &'static str {
        "macOS Keychain"
    }

    fn save_key(&self, key: &str) -> Result<(), SecretError> {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Err(SecretError::Invalid("API key tidak boleh kosong.".into()));
        }
        let output = Command::new("/usr/bin/security")
            .args([
                "add-generic-password",
                "-U",
                "-s",
                &self.service,
                "-a",
                &self.account,
                "-w",
                trimmed,
            ])
            .output()
            .map_err(|e| SecretError::Command(e.to_string()))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(SecretError::Command(err.trim().to_string()));
        }
        Ok(())
    }

    fn get_key(&self) -> Result<Option<String>, SecretError> {
        let output = Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-s",
                &self.service,
                "-a",
                &self.account,
                "-w",
            ])
            .output()
            .map_err(|e| SecretError::Command(e.to_string()))?;
        if !output.status.success() {
            return Ok(None);
        }
        let key = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if key.is_empty() {
            Ok(None)
        } else {
            Ok(Some(key))
        }
    }

    fn delete_key(&self) -> Result<(), SecretError> {
        let _ = Command::new("/usr/bin/security")
            .args([
                "delete-generic-password",
                "-s",
                &self.service,
                "-a",
                &self.account,
            ])
            .output();
        Ok(())
    }
}

/// Mask an API key for safe display in UI/logs.
pub fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    let len = trimmed.chars().count();
    if len <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = trimmed.chars().take(4).collect();
    let suffix: String = trimmed
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{prefix}••••••••{suffix}")
}
