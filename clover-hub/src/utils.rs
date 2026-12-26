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

/// Errors produced by [`ZenohQueryExt`] typed JSON query helpers.
#[derive(Debug, thiserror::Error)]
pub enum ZenohQueryError {
  #[error("failed to serialize request payload: {0}")]
  Serialize(#[from] serde_json::Error),
  #[error("zenoh query failed: {0}")]
  Query(String),
  #[error("no reply received from queryable")]
  EmptyReply,
  #[error("queryable returned an error reply: {0}")]
  ReplyError(String),
  #[error("reply payload is not valid UTF-8: {0}")]
  PayloadUtf8(String),
  #[error("failed to deserialize reply payload: {0}")]
  Deserialize(serde_json::Error),
  #[error("remote API error: {0}")]
  ApiError(String),
  #[error("zenoh query timed out")]
  Timeout,
  #[error("status subscriber channel closed")]
  ChannelClosed,
}

/// Extension trait on [`zenoh::Session`] for typed JSON/raw request-reply queries
/// and status-broadcaster waits, eliminating nested reply-unwrapping pyramids.
pub trait ZenohQueryExt {
  /// Sends a Zenoh `get` query (with optional JSON-serialized `req` payload and
  /// optional reply timeout) and returns raw payload bytes from the first reply.
  fn query_bytes(
    &self,
    key_expr: &str,
    payload: Option<Vec<u8>>,
    timeout: Option<std::time::Duration>,
  ) -> impl std::future::Future<Output = Result<Vec<u8>, ZenohQueryError>> + Send;

  /// Sends a Zenoh `get` query and decodes the first reply payload as UTF-8 `String`.
  fn query_string(
    &self,
    key_expr: &str,
    timeout: Option<std::time::Duration>,
  ) -> impl std::future::Future<Output = Result<String, ZenohQueryError>> + Send;

  /// Sends a Zenoh `get` query (with optional JSON-serialized `req` payload) and
  /// deserializes the first reply into `Resp`.
  fn query_json<Req, Resp>(
    &self,
    key_expr: &str,
    req: Option<&Req>,
  ) -> impl std::future::Future<Output = Result<Resp, ZenohQueryError>> + Send
  where
    Req: serde::Serialize + Sync,
    Resp: serde::de::DeserializeOwned;

  /// Variant of [`ZenohQueryExt::query_json`] with an explicit reply `timeout`.
  fn query_json_timeout<Req, Resp>(
    &self,
    key_expr: &str,
    req: Option<&Req>,
    timeout: Option<std::time::Duration>,
  ) -> impl std::future::Future<Output = Result<Resp, ZenohQueryError>> + Send
  where
    Req: serde::Serialize + Sync,
    Resp: serde::de::DeserializeOwned;

  /// Sends a Zenoh `get` query expecting a Warehouse [`ApiResponse<T>`](crate::server::warehouse::ipc::ApiResponse)
  /// envelope and unwraps its `data` field or returns [`ZenohQueryError::ApiError`].
  fn query_api<Req, T>(
    &self,
    key_expr: &str,
    req: Option<&Req>,
  ) -> impl std::future::Future<Output = Result<T, ZenohQueryError>> + Send
  where
    Req: serde::Serialize + Sync,
    T: serde::de::DeserializeOwned;

  /// Waits for a status broadcaster on `status_topic` by subscribing and periodically
  /// polling the Zenoh cache every `poll_interval` until `predicate(&status)` is true.
  fn wait_for_status<F>(
    &self,
    status_topic: &str,
    poll_interval: std::time::Duration,
    timeout: Option<std::time::Duration>,
    predicate: F,
  ) -> impl std::future::Future<Output = Result<String, ZenohQueryError>> + Send
  where
    F: Fn(&str) -> bool + Send + Sync;
}

impl ZenohQueryExt for zenoh::Session {
  async fn query_bytes(
    &self,
    key_expr: &str,
    payload: Option<Vec<u8>>,
    timeout: Option<std::time::Duration>,
  ) -> Result<Vec<u8>, ZenohQueryError> {
    let builder = self.get(key_expr);
    let replies = match payload {
      Some(bytes) => builder.payload(bytes).await,
      None => builder.await,
    }
    .map_err(|e| ZenohQueryError::Query(e.to_string()))?;

    let reply = match timeout {
      Some(dur) => tokio::time::timeout(dur, replies.recv_async())
        .await
        .map_err(|_| ZenohQueryError::Timeout)?
        .map_err(|_| ZenohQueryError::EmptyReply)?,
      None => replies
        .recv_async()
        .await
        .map_err(|_| ZenohQueryError::EmptyReply)?,
    };

    let sample = reply
      .into_result()
      .map_err(|e| ZenohQueryError::ReplyError(format!("{e:?}")))?;
    Ok(sample.payload().to_bytes().to_vec())
  }

  async fn query_string(
    &self,
    key_expr: &str,
    timeout: Option<std::time::Duration>,
  ) -> Result<String, ZenohQueryError> {
    let bytes = self.query_bytes(key_expr, None, timeout).await?;
    String::from_utf8(bytes).map_err(|e| ZenohQueryError::PayloadUtf8(e.to_string()))
  }

  async fn query_json<Req, Resp>(
    &self,
    key_expr: &str,
    req: Option<&Req>,
  ) -> Result<Resp, ZenohQueryError>
  where
    Req: serde::Serialize + Sync,
    Resp: serde::de::DeserializeOwned,
  {
    self.query_json_timeout(key_expr, req, None).await
  }

  async fn query_json_timeout<Req, Resp>(
    &self,
    key_expr: &str,
    req: Option<&Req>,
    timeout: Option<std::time::Duration>,
  ) -> Result<Resp, ZenohQueryError>
  where
    Req: serde::Serialize + Sync,
    Resp: serde::de::DeserializeOwned,
  {
    let payload = match req {
      Some(body) => Some(serde_json::to_vec(body)?),
      None => None,
    };
    let bytes = self.query_bytes(key_expr, payload, timeout).await?;
    serde_json::from_slice::<Resp>(&bytes).map_err(ZenohQueryError::Deserialize)
  }

  async fn query_api<Req, T>(
    &self,
    key_expr: &str,
    req: Option<&Req>,
  ) -> Result<T, ZenohQueryError>
  where
    Req: serde::Serialize + Sync,
    T: serde::de::DeserializeOwned,
  {
    let resp: crate::server::warehouse::ipc::ApiResponse<T> =
      self.query_json(key_expr, req).await?;
    if !resp.ok {
      return Err(ZenohQueryError::ApiError(
        resp.error.unwrap_or_else(|| "unknown error".to_string()),
      ));
    }
    resp
      .data
      .ok_or_else(|| ZenohQueryError::ApiError("missing response data".to_string()))
  }

  async fn wait_for_status<F>(
    &self,
    status_topic: &str,
    poll_interval: std::time::Duration,
    timeout: Option<std::time::Duration>,
    predicate: F,
  ) -> Result<String, ZenohQueryError>
  where
    F: Fn(&str) -> bool + Send + Sync,
  {
    let subscriber = self
      .declare_subscriber(status_topic)
      .await
      .map_err(|e| ZenohQueryError::Query(e.to_string()))?;

    if let Ok(status) = self
      .query_string(status_topic, Some(std::time::Duration::from_millis(100)))
      .await
    {
      if predicate(&status) {
        return Ok(status);
      }
    }

    let wait_loop = async {
      let mut poll = tokio::time::interval(poll_interval);
      poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
      loop {
        tokio::select! {
          res = subscriber.recv_async() => {
            match res {
              Ok(sample) => {
                if let Ok(status) = sample.payload().try_to_string() {
                  if predicate(status.as_ref()) {
                    return Ok(status.to_string());
                  }
                }
              }
              Err(_) => return Err(ZenohQueryError::ChannelClosed),
            }
          }
          _ = poll.tick() => {
            if let Ok(status) = self
              .query_string(status_topic, Some(std::time::Duration::from_millis(150)))
              .await
            {
              if predicate(&status) {
                return Ok(status);
              }
            }
          }
        }
      }
    };

    match timeout {
      Some(dur) => tokio::time::timeout(dur, wait_loop)
        .await
        .map_err(|_| ZenohQueryError::Timeout)?,
      None => wait_loop.await,
    }
  }
}
