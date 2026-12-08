//! Secrets stockés dans le trousseau macOS ou le Gestionnaire d'identifiants Windows.
//! Aucun mot de passe n'est écrit dans le fichier de configuration.

use crate::error::{AppError, AppResult};

const SERVICE: &str = "fr.cio.server-manager";

fn entry(service_id: &str) -> AppResult<keyring::Entry> {
    keyring::Entry::new(SERVICE, &format!("service:{service_id}")).map_err(|e| AppError::Keyring(e.to_string()))
}

pub fn set_password(service_id: &str, password: &str) -> AppResult<()> {
    if password.is_empty() {
        return delete_password(service_id);
    }
    entry(service_id)?.set_password(password).map_err(|e| AppError::Keyring(e.to_string()))
}

pub fn get_password(service_id: &str) -> AppResult<Option<String>> {
    match entry(service_id)?.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(AppError::Keyring(e.to_string())),
    }
}

pub fn has_password(service_id: &str) -> bool {
    matches!(get_password(service_id), Ok(Some(_)))
}

pub fn delete_password(service_id: &str) -> AppResult<()> {
    match entry(service_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(AppError::Keyring(e.to_string())),
    }
}
