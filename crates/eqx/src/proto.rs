use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use eqx_dsp::EqSettings;
use serde::{Deserialize, Serialize};

pub fn config_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home).join(".config").join("eqx")
}

pub fn socket_path() -> PathBuf {
    config_dir().join("eqx.sock")
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Status,
    Get,
    Set { settings: EqSettings },
    ListPresets,
    LoadPreset { name: String },
    SavePreset { name: String },
    ListApps,
    ListOutputs,
    SetOutput { uid: String },
    ListAudioUnits,
    AddAudioUnit { subtype: String, manufacturer: String },
    SetAppVolume { key: String, gain: f64 },
    ClearApp { key: String },
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Response {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub settings: Option<EqSettings>,
    #[serde(default)]
    pub presets: Option<Vec<String>>,
    #[serde(default)]
    pub status: Option<Status>,
    #[serde(default)]
    pub apps: Option<Vec<AppInfo>>,
    #[serde(default)]
    pub audio_units: Option<Vec<AuItem>>,
    #[serde(default)]
    pub outputs: Option<Vec<OutputItem>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct OutputItem {
    pub uid: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct AuItem {
    pub name: String,
    pub subtype: String,
    pub manufacturer: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct AppInfo {
    pub key: String,
    pub pid: i32,
    pub running: bool,
    pub controlled: bool,
    pub gain: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Status {
    pub output_uid: String,
    pub sample_rate: f64,
    pub in_rms: f64,
    pub out_rms: f64,
    pub callbacks: u64,
    pub unsupported: u64,
    #[serde(default)]
    pub spectrum: Vec<f32>,
}

impl Response {
    pub fn ok() -> Self {
        Self { ok: true, ..Default::default() }
    }
    pub fn err(e: impl ToString) -> Self {
        Self { ok: false, error: Some(e.to_string()), ..Default::default() }
    }
}

pub struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Client {
    pub fn connect() -> Result<Client, String> {
        let s = UnixStream::connect(socket_path()).map_err(|e| format!("daemon not running ({e}); start it with: open -n target/eqx.app --args run"))?;
        s.set_read_timeout(Some(Duration::from_secs(3))).ok();
        let writer = s.try_clone().map_err(|e| e.to_string())?;
        Ok(Client { reader: BufReader::new(s), writer })
    }

    pub fn call(&mut self, req: &Request) -> Result<Response, String> {
        let mut line = serde_json::to_string(req).map_err(|e| e.to_string())?;
        line.push('\n');
        self.writer.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        let mut resp = String::new();
        self.reader.read_line(&mut resp).map_err(|e| e.to_string())?;
        if resp.is_empty() {
            return Err("daemon closed connection".into());
        }
        serde_json::from_str(&resp).map_err(|e| e.to_string())
    }
}
