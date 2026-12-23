use std::fmt;

/// `code` 给程序判断，`msg` 直接展示给用户。
#[derive(Debug, Clone)]
pub struct Error {
    pub code: &'static str,
    pub msg: String,
}
pub type Result<T> = std::result::Result<T, Error>;

pub fn err<T>(code: &'static str, msg: impl Into<String>) -> Result<T> {
    Err(Error { code, msg: msg.into() })
}
impl Error {
    pub fn new(code: &'static str, msg: impl Into<String>) -> Self {
        Error { code, msg: msg.into() }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.msg, self.code)
    }
}
impl std::error::Error for Error {}

macro_rules! from_err {
    ($t:ty, $code:literal, $msg:literal) => {
        impl From<$t> for Error {
            fn from(e: $t) -> Self {
                Error { code: $code, msg: format!(concat!($msg, "：{}"), e) }
            }
        }
    };
}
from_err!(rusqlite::Error, "storage", "数据库读写失败");
from_err!(std::io::Error, "io", "文件读写失败");
from_err!(serde_json::Error, "format", "数据格式不正确");
from_err!(base64::DecodeError, "format", "Base64 格式不正确");
from_err!(ciborium::de::Error<std::io::Error>, "format", "数据格式不正确");
from_err!(ciborium::ser::Error<std::io::Error>, "format", "数据编码失败");
from_err!(clatter::error::HandshakeError, "channel", "加密通道失败");
from_err!(clatter::error::TransportError, "channel", "加密通道失败");
from_err!(ssh_key::Error, "ssh", "SSH 密钥无法解析");
