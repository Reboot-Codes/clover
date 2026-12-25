use anyhow::anyhow;
use chrono::prelude::{
  DateTime,
  Utc,
};
use log::{
  debug,
  error,
};
use os_path::OsPath;
use serde::Deserialize;
use simple_error::SimpleError;
use std::hash::{
  DefaultHasher,
  Hash,
  Hasher,
};
use tokio::{
  fs,
  io::AsyncReadExt,
};

pub struct RecvSync<T>(pub std::sync::mpsc::Receiver<T>);

unsafe impl<T> Sync for RecvSync<T> {}

/// formats like "2001-07-08T00:34:60.026490+09:30"
pub fn iso8601(st: &std::time::SystemTime) -> String {
  let dt: DateTime<Utc> = st.clone().into();
  format!("{}", dt.format("%+"))
}

#[allow(dead_code)]
pub fn calculate_hash<T: Hash>(t: &T) -> u64 {
  let mut s = DefaultHasher::new();
  t.hash(&mut s);
  s.finish()
}

pub async fn read_file(path: OsPath) -> Result<String, SimpleError> {
  let mut err = None;
  let mut ret = None;
  let mut contents = String::new();

  if path.exists() {
    match fs::File::open(path.to_path()).await {
      Ok(mut file) => match file.read_to_string(&mut contents).await {
        Ok(_) => {
          ret = Some(contents);
        }
        Err(e) => {
          err = Some(SimpleError::from(e));
        }
      },
      Err(e) => err = Some(SimpleError::from(e)),
    }
  } else {
    err = Some(SimpleError::new("Path does not exist!"));
  }

  match err {
    Some(e) => Err(e),
    None => match ret {
      Some(val) => Ok(val),
      None => Err(SimpleError::new(
        "Impossible state, no error reported but return value is missing!",
      )),
    },
  }
}

pub fn deserialize_base64<T>(slice: &[u8]) -> Result<T, anyhow::Error>
where
  T: for<'a> Deserialize<'a>,
{
  let mut ret = None;
  let mut err: Option<anyhow::Error> = None;

  debug!("Input: {}", std::str::from_utf8(slice).unwrap());

  match base64::Engine::decode(&base64::prelude::BASE64_STANDARD, slice) {
    Ok(msg_vec) => match std::str::from_utf8(&msg_vec) {
      Ok(msg_str) => match serde_json_lenient::from_str(msg_str) {
        Ok(msg_obj) => {
          ret = Some(msg_obj);
        }
        Err(e) => {
          error!("Failed to deserialize data...");
          err = Some(e.into());
        }
      },
      Err(e) => {
        error!("Failed to turn base64 into a UTF-8 String...");
        err = Some(e.into());
      }
    },
    Err(e) => {
      error!("Failed to turn data into base64 bytes...");
      err = Some(e.into());
    }
  }

  match ret {
    Some(obj) => return Ok(obj),
    None => match err {
      Some(e) => Err(e.into()),
      None => Err(anyhow!("Damn... no error but couldn't return an object?")),
    },
  }
}

pub fn configure_zenoh(
  config_steps: Vec<(&str, &str)>,
) -> Result<zenoh::Config, Box<dyn std::error::Error + Send + Sync>> {
  let mut zenoh_config = zenoh::Config::default();

  let mut config_ret = None;

  for config_step in config_steps {
    match zenoh_config.insert_json5(config_step.0, config_step.1) {
      Ok(_) => {}
      Err(err) => {
        config_ret = Some(Err(err));
        break;
      }
    }
  }

  match config_ret {
    Some(err) => {
      return err;
    }
    None => {
      return Ok(zenoh_config);
    }
  }
}

/// Opens an authenticated local Zenoh client session against `tcp/localhost:{port}`,
/// falling back to an unauthenticated session if the running router does not have
/// `auth_usrpwd` enabled.
pub async fn open_zenoh_client(
  port: u16,
  auth: Option<(&str, &str)>,
) -> Result<zenoh::Session, Box<dyn std::error::Error + Send + Sync>> {
  let endpoint = format!("[\"tcp/localhost:{port}\"]");
  let base_steps = vec![
    ("connect/endpoints", endpoint.as_str()),
    (
      "timestamping/enabled",
      r#"{ router: true, peer: true, client: true }"#,
    ),
    ("mode", "\"client\""),
  ];

  if let Some((user, password)) = auth.filter(|(u, p)| !u.is_empty() && !p.is_empty()) {
    let user_json = serde_json::to_string(user)?;
    let pass_json = serde_json::to_string(password)?;
    let mut auth_steps = base_steps.clone();
    auth_steps.push(("transport/auth/usrpwd/user", &user_json));
    auth_steps.push(("transport/auth/usrpwd/password", &pass_json));
    let auth_cfg = configure_zenoh(auth_steps)?;
    match zenoh::open(auth_cfg).await {
      Ok(session) => return Ok(session),
      Err(e) => {
        tracing::warn!(
          "Authenticated Zenoh client open failed ({e}); retrying without auth_usrpwd"
        );
      }
    }
  }

  let cfg = configure_zenoh(base_steps)?;
  zenoh::open(cfg).await
}
