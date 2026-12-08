use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Invalid(String),
    #[error("Service introuvable : {0}")]
    NotFound(String),
    #[error("{0}")]
    Process(String),
    #[error("Délai dépassé : {0}")]
    Timeout(String),
    #[error("Erreur d'entrée/sortie : {0}")]
    Io(#[from] std::io::Error),
    #[error("Erreur JSON : {0}")]
    Json(#[from] serde_json::Error),
    #[error("Trousseau : {0}")]
    Keyring(String),
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
