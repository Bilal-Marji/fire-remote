//! The layout: one line of text per button, stored in %APPDATA%\FireRemote\config.json.
use crate::remote::BUTTONS;
use serde_json::{Map, Value};
use std::{fs, io, path::{Path, PathBuf}};

pub struct Config {
    path: PathBuf,
    pub text: Vec<String>,
}

pub fn default_path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("FireRemote").join("config.json")
}

impl Config {
    /// Never fails: a missing file means defaults, and a damaged one is kept aside and reported.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let mut c = Config { path: path.into(), text: BUTTONS.iter().map(|b| b.default.to_string()).collect() };
        let raw = match fs::read_to_string(path) {
            Ok(r) => r,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (c, None),
            Err(e) => return (c, Some(format!("Couldn't read your settings, so defaults are in use ({e}).")))
        };
        match serde_json::from_str::<Map<String, Value>>(raw.trim_start_matches('\u{feff}')) {
            Ok(map) => {
                for (i, b) in BUTTONS.iter().enumerate() {
                    if let Some(v) = map.get(b.id).and_then(Value::as_str) { c.text[i] = v.into(); }
                }
                (c, None)
            }
            Err(_) => {
                let kept = path.with_extension("json.unreadable");
                let _ = fs::copy(path, &kept);
                (c, Some(format!("Your settings file was damaged, so defaults are in use. The old one is kept as {}.", kept.display())))
            }
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let map: Map<String, Value> = BUTTONS.iter().zip(&self.text).map(|(b, t)| (b.id.into(), t.as_str().into())).collect();
        if let Some(dir) = self.path.parent() { fs::create_dir_all(dir)?; }
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&map)? + "\n")?;
        fs::rename(tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fire_remote_{}_{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d.join("config.json")
    }

    #[test]
    fn survives_a_restart() {
        let p = temp("restart");
        let (mut c, w) = Config::load(&p);
        assert!(w.is_none());
        c.text[2] = "open https://a.b/?q=\"x\"".into();
        c.save().unwrap();
        c.save().unwrap();
        assert_eq!(Config::load(&p).0.text, c.text);
        fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }

    #[test]
    fn reads_version_1_files_and_keeps_damaged_ones() {
        let p = temp("damaged");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "{\r\n  \"power\": \"Escape\",\r\n  \"app1\": \"\"\r\n}\r\n").unwrap();
        let c = Config::load(&p).0;
        assert_eq!((c.text[0].as_str(), c.text[17].as_str(), c.text[2].as_str()), ("Escape", "", "Up arrow"));
        fs::write(&p, "{oops").unwrap();
        assert!(Config::load(&p).1.is_some());
        assert_eq!(fs::read_to_string(p.with_extension("json.unreadable")).unwrap(), "{oops");
        fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}
