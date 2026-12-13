//! The operator token `login` keeps, which signs a leaf region's account calls.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// `<account id>:<token> <expires at ms>`, one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorToken {
    pub account: u32,
    pub token: String,
    pub expires_at_ms: u64,
}

impl OperatorToken {
    fn parse(line: &str) -> Option<Self> {
        let (account, rest) = line.trim_end().split_once(':')?;
        let (token, expires_at_ms) = rest.split_once(' ')?;
        let shaped = token.len() == 32 && token.bytes().all(|byte| byte.is_ascii_alphanumeric());
        if !shaped {
            return None;
        }

        Some(Self {
            account: account.parse().ok()?,
            token: token.to_owned(),
            expires_at_ms: expires_at_ms.parse().ok()?,
        })
    }

    fn line(&self) -> String {
        format!("{} {}", self.header(), self.expires_at_ms)
    }

    /// The `x-operator-token` value.
    pub fn header(&self) -> String {
        format!("{}:{}", self.account, self.token)
    }
}

/// `$XDG_CONFIG_HOME/open-shen/operator`, else under `$HOME/.config`.
pub fn default_path(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let config = match env("XDG_CONFIG_HOME").filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env("HOME")?).join(".config"),
    };

    Some(config.join("open-shen").join("operator"))
}

/// The header to send: the variable's token as is, else the file's while it lives.
///
/// `Err` names an expired file, which sends nothing.
pub fn header(
    variable: Option<&str>,
    file: Option<&Path>,
    now_ms: u64,
) -> Result<Option<String>, PathBuf> {
    if let Some(variable) = variable {
        return Ok(Some(variable.to_owned()));
    }

    let Some(path) = file else { return Ok(None) };
    let Some(stored) = load(path) else {
        return Ok(None);
    };
    match stored.expires_at_ms > now_ms {
        true => Ok(Some(stored.header())),
        false => Err(path.to_owned()),
    }
}

/// Written with mode 0600, since the token signs account calls.
pub fn store(path: &Path, token: &OperatorToken) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }

    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    // An older file keeps its mode through `open`, so we set it again.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }

    io::Write::write_all(&mut file, format!("{}\n", token.line()).as_bytes())
}

/// The stored token, if the file holds one.
pub fn load(path: &Path) -> Option<OperatorToken> {
    OperatorToken::parse(&fs::read_to_string(path).ok()?)
}

pub fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "Abc123Abc123Abc123Abc123Abc123Ab";

    fn token(expires_at_ms: u64) -> OperatorToken {
        OperatorToken { account: 7, token: TOKEN.to_owned(), expires_at_ms }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("open-shen-cli-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("open-shen").join("operator")
    }

    #[test]
    fn the_token_line_round_trips() {
        let line = token(1_000).line();

        assert_eq!(line, format!("7:{TOKEN} 1000"));
        assert_eq!(OperatorToken::parse(&line), Some(token(1_000)));
        assert_eq!(token(1_000).header(), format!("7:{TOKEN}"));
        for bad in [
            "",
            "7:x 1000",
            &format!("{TOKEN} 1000"),
            &format!("7:{TOKEN}"),
        ] {
            assert_eq!(OperatorToken::parse(bad), None, "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn login_writes_the_token_file_with_mode_0600() {
        use std::os::unix::fs::PermissionsExt;

        let path = scratch("mode");
        store(&path, &token(1_000)).unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(load(&path), Some(token(1_000)));
        remove(&path).unwrap();
        assert_eq!(load(&path), None);
        remove(&path).unwrap();
    }

    #[test]
    fn the_operator_variable_overrides_the_file() {
        let path = scratch("variable");
        store(&path, &token(1_000)).unwrap();

        let sent = header(Some("8:override"), Some(&path), 10);
        assert_eq!(sent, Ok(Some("8:override".to_owned())));
        assert_eq!(
            header(None, Some(&path), 10),
            Ok(Some(format!("7:{TOKEN}")))
        );
        assert_eq!(header(None, None, 10), Ok(None));
        remove(&path).unwrap();
    }

    #[test]
    fn an_expired_token_file_is_not_sent() {
        let path = scratch("expired");
        store(&path, &token(1_000)).unwrap();

        assert_eq!(header(None, Some(&path), 1_000), Err(path.clone()));
        let missing = path.with_file_name("missing");
        assert_eq!(header(None, Some(&missing), 1_000), Ok(None));
        remove(&path).unwrap();
    }

    #[test]
    fn the_default_path_prefers_xdg_config_home() {
        let env = |xdg: Option<&str>| {
            let xdg = xdg.map(str::to_owned);
            move |name: &str| match name {
                "XDG_CONFIG_HOME" => xdg.clone(),
                "HOME" => Some("/home/op".to_owned()),
                _ => None,
            }
        };

        let xdg = default_path(env(Some("/cfg"))).unwrap();
        assert_eq!(xdg, PathBuf::from("/cfg/open-shen/operator"));
        let home = default_path(env(None)).unwrap();
        assert_eq!(home, PathBuf::from("/home/op/.config/open-shen/operator"));
        assert_eq!(default_path(|_| None), None);
    }
}
