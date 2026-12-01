use serde::Serialize;

/// Error returned to the UI. Serialised as a plain message string.
#[derive(Debug)]
pub struct CmdError(pub String);

impl Serialize for CmdError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl From<musictify_library::Error> for CmdError {
    fn from(e: musictify_library::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<std::io::Error> for CmdError {
    fn from(e: std::io::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<tauri::Error> for CmdError {
    fn from(e: tauri::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<&str> for CmdError {
    fn from(e: &str) -> Self {
        Self(e.to_string())
    }
}

impl From<String> for CmdError {
    fn from(e: String) -> Self {
        Self(e)
    }
}

pub type CmdResult<T> = Result<T, CmdError>;
