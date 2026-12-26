use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Pc,
    Notebook,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Pc => "pc",
            Role::Notebook => "notebook",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub role: Role,
    pub peer: String,
    pub side: String,
    /// Máquina por la que suenan las dos.
    pub output: Role,
    pub kvm: bool,
    pub audio: bool,
    pub mic: bool,
    pub clip: bool,
    pub notify: bool,
}

#[derive(Clone)]
pub struct Paths {
    /// ~/.config/stations
    pub config: PathBuf,
    /// $XDG_RUNTIME_DIR/stations
    pub runtime: PathBuf,
}

impl Paths {
    pub fn from_env() -> Self {
        let var = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let home = var("HOME").unwrap_or_default();
        Paths {
            config: var("XDG_CONFIG_HOME")
                .unwrap_or_else(|| home.join(".config"))
                .join("stations"),
            runtime: var("XDG_RUNTIME_DIR")
                .unwrap_or_else(std::env::temp_dir)
                .join("stations"),
        }
    }
}

impl Config {
    pub fn parse(text: &str) -> Option<Self> {
        let get = |key: &str| {
            text.lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v)
        };
        // Lo que no esté escrito queda activado.
        let flag = |key: &str| get(key) != Some("off");
        let role = match get("ROLE")? {
            "pc" => Role::Pc,
            "notebook" => Role::Notebook,
            _ => return None,
        };
        let peer = get("PEER")?;
        peer.parse::<std::net::Ipv4Addr>().ok()?;
        Some(Config {
            role,
            peer: peer.into(),
            side: get("SIDE").unwrap_or("right").into(),
            output: match get("OUTPUT") {
                Some("notebook") => Role::Notebook,
                _ => Role::Pc,
            },
            kvm: flag("KVM"),
            audio: flag("AUDIO"),
            mic: flag("MIC"),
            clip: flag("CLIP"),
            notify: flag("NOTIFY"),
        })
    }

    pub fn load(paths: &Paths) -> Option<Self> {
        Self::parse(&fs::read_to_string(paths.config.join("config")).ok()?)
    }
}
