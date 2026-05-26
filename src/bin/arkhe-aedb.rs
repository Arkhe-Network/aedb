use aedb::config::AedbConfig;
use aedb::commit::validation::Mutation;
use aedb::query::plan::ConsistencyMode;
use aedb::AedbInstance;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::io::{self, BufRead, Write};
use std::path::Path;

#[derive(Deserialize)]
#[serde(tag = "action")]
enum Command {
    Insert {
        key: String,
        value: JsonValue,
    },
    Get {
        key: String,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
enum Response {
    Success { success: bool },
    Data { data: Option<JsonValue> },
    Error { error: String },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // In a real scenario, you'd specify a persistent path. For the bridge simulation,
    // we use a static data dir if configured, else temp for this session.
    let data_dir = std::env::var("AEDB_DATA_DIR").unwrap_or_else(|_| ".arkhe_db".to_string());
    std::fs::create_dir_all(&data_dir)?;

    let db = AedbInstance::open(AedbConfig::default(), Path::new(&data_dir))?;

    let stdin = io::stdin();
    let mut stdout = io::stdout();

    // Make sure project and scope exist for KVs
    let _ = db.create_project("arkhe").await;
    let _ = db.create_scope("arkhe", "registry").await;

    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }

        let cmd: Result<Command, _> = serde_json::from_str(&line);
        match cmd {
            Ok(Command::Insert { key, value }) => {
                let val_str = serde_json::to_string(&value)?;

                let mutation = Mutation::KvSet {
                    project_id: "arkhe".to_string(),
                    scope_id: "registry".to_string(),
                    key: key.into_bytes(),
                    value: val_str.into_bytes(),
                };

                match db.commit_with_preflight(mutation).await {
                    Ok(_) => {
                        let _ = serde_json::to_writer(&mut stdout, &Response::Success { success: true });
                    }
                    Err(e) => {
                        let err_str = format!("{}", e);
                        let _ = serde_json::to_writer(&mut stdout, &Response::Error { error: err_str });
                    }
                }
            }
            Ok(Command::Get { key }) => {
                match db.kv_get_no_auth("arkhe", "registry", key.as_bytes(), ConsistencyMode::AtLatest).await {
                    Ok(Some(entry)) => {
                        if let Ok(s) = String::from_utf8(entry.value) {
                            if let Ok(json) = serde_json::from_str::<JsonValue>(&s) {
                                let _ = serde_json::to_writer(&mut stdout, &Response::Data { data: Some(json) });
                            } else {
                                let _ = serde_json::to_writer(&mut stdout, &Response::Data { data: None });
                            }
                        } else {
                            let _ = serde_json::to_writer(&mut stdout, &Response::Data { data: None });
                        }
                    }
                    Ok(None) => {
                        let _ = serde_json::to_writer(&mut stdout, &Response::Data { data: None });
                    }
                    Err(e) => {
                        let err_str = format!("{}", e);
                        let _ = serde_json::to_writer(&mut stdout, &Response::Error { error: err_str });
                    }
                }
            }
            Err(e) => {
                let _ = serde_json::to_writer(&mut stdout, &Response::Error { error: format!("Invalid command: {}", e) });
            }
        }
        println!();
        let _ = stdout.flush();
    }

    Ok(())
}
