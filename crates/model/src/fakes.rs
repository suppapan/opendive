//! Stand-ins for the network, for Codex and for Claude Code. Tests use them: no test calls a real
//! model or spends real money.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use opendive_core::Stop;
use serde_json::{Value, json};

use crate::codex::Wire;
use crate::transport::{Answer, JSON, Transport};

/// One request a [`FakeTransport`] was asked to send. One that only asks for what is at an address
/// has no body.
#[derive(Debug, Clone, PartialEq)]
pub struct Posted {
    pub url: String,
    pub key: Option<String>,
    /// How the body said it was written.
    pub content_type: String,
    /// The body, read back from the JSON that was sent. Nothing for a body that is not JSON.
    pub body: Value,
    /// The body as it was sent.
    pub bytes: Vec<u8>,
}

/// A network that answers with what it was given, in order, and keeps every request.
/// A clone shares that record, so a test keeps one clone and gives the other away.
#[derive(Debug, Clone, Default)]
pub struct FakeTransport {
    answers: Arc<Mutex<VecDeque<Result<Answer, String>>>>,
    posted: Arc<Mutex<Vec<Posted>>>,
}

impl FakeTransport {
    /// Answers the next request with this status and body.
    pub fn answering(status: u16, body: &str) -> Self {
        let transport = Self::default();
        transport.then(Ok(Answer {
            status,
            body: body.to_owned(),
        }));
        transport
    }

    /// Fails the next request, as when there is no connection.
    pub fn failing(reason: &str) -> Self {
        let transport = Self::default();
        transport.then(Err(reason.to_owned()));
        transport
    }

    pub fn then(&self, answer: Result<Answer, String>) {
        self.answers.lock().expect("the answers").push_back(answer);
    }

    /// Every request, in order.
    pub fn posted(&self) -> Vec<Posted> {
        self.posted.lock().expect("the record of requests").clone()
    }
}

impl Transport for FakeTransport {
    fn post(&self, url: &str, key: Option<&str>, content_type: &str, body: &[u8]) -> Result<Answer, String> {
        let read = if content_type == JSON {
            serde_json::from_slice(body).map_err(|error| format!("the request was not JSON: {error}"))?
        } else {
            Value::Null
        };
        self.answer(Posted {
            url: url.to_owned(),
            key: key.map(str::to_owned),
            content_type: content_type.to_owned(),
            body: read,
            bytes: body.to_vec(),
        })
    }

    fn get(&self, url: &str) -> Result<Answer, String> {
        self.answer(Posted {
            url: url.to_owned(),
            key: None,
            content_type: String::new(),
            body: Value::Null,
            bytes: Vec::new(),
        })
    }
}

impl FakeTransport {
    /// Keeps the request, and gives the next answer.
    fn answer(&self, posted: Posted) -> Result<Answer, String> {
        self.posted.lock().expect("the record of requests").push(posted);
        self.answers
            .lock()
            .expect("the answers")
            .pop_front()
            .unwrap_or_else(|| Err("the fake has no more answers".to_owned()))
    }
}

/// A Codex signed in with ChatGPT, which answers each request at once and keeps every message.
/// A clone is the same Codex.
#[derive(Debug, Clone)]
pub struct FakeCodex {
    /// What `account/read` answers with.
    pub account: Value,
    /// What `model/list` answers with.
    pub models: Value,
    /// What `config/read` answers with.
    pub config: Value,
    /// What is told of once a turn is started, in order: a method, and its params beside the thread.
    pub turn: Vec<(&'static str, Value)>,
    /// Asked to stop as soon as a turn is started, as when the person presses Stop during it.
    pub stopping: Option<Stop>,
    sent: Arc<Mutex<Vec<Value>>>,
    unread: Arc<Mutex<VecDeque<Value>>>,
}

impl FakeCodex {
    /// Writes `reply` in every turn.
    pub fn replying(reply: &str) -> Self {
        Self {
            account: json!({ "account": { "type": "chatgpt", "email": null, "planType": "plus" } }),
            models: json!({ "data": [
                { "model": "words-only", "displayName": "Words Only", "isDefault": false, "inputModalities": ["text"] },
                { "model": "small", "displayName": "Small", "isDefault": false, "inputModalities": ["text", "image"] },
                { "model": "usual", "displayName": "Usual", "isDefault": true, "inputModalities": ["text", "image"] },
            ] }),
            config: json!({ "config": { "mcp_servers": { "files": { "command": "files" } } } }),
            turn: vec![
                ("item/completed", json!({ "item": { "type": "agentMessage", "text": reply } })),
                ("turn/completed", json!({ "turn": { "status": "completed" } })),
            ],
            stopping: None,
            sent: Arc::default(),
            unread: Arc::default(),
        }
    }

    /// Every message it was sent, in order.
    pub fn sent(&self) -> Vec<Value> {
        self.sent.lock().expect("the record of messages").clone()
    }

    /// The params of each request of this kind, in order.
    pub fn asked(&self, method: &str) -> Vec<Value> {
        let sent = self.sent();
        sent.iter()
            .filter(|message| message["method"] == method)
            .map(|message| message["params"].clone())
            .collect()
    }

    fn tell(&self, message: Value) {
        self.unread.lock().expect("the messages not read yet").push_back(message);
    }
}

impl Wire for FakeCodex {
    fn send(&mut self, message: &Value) -> Result<(), String> {
        self.sent.lock().expect("the record of messages").push(message.clone());
        let (Some(id), Some(method)) = (message.get("id"), message["method"].as_str()) else {
            return Ok(());
        };
        let result = match method {
            "account/read" => self.account.clone(),
            "model/list" => self.models.clone(),
            "config/read" => self.config.clone(),
            "thread/start" => json!({ "thread": { "id": "thread-1" } }),
            "turn/start" => json!({ "turn": { "id": "turn-1" } }),
            _ => json!({}),
        };
        self.tell(json!({ "id": id, "result": result }));
        if method == "turn/start" {
            for (method, params) in &self.turn {
                let mut message = json!({ "method": method, "params": params });
                message["params"]["threadId"] = "thread-1".into();
                // Only what Codex asks for has a number, and only that is answered.
                if method.contains("request") {
                    message["id"] = "codex-1".into();
                }
                self.tell(message);
            }
            if let Some(stop) = &self.stopping {
                stop.ask();
            }
        }
        Ok(())
    }

    fn receive(&mut self, _wait: Duration) -> Result<Option<Value>, String> {
        let message = self.unread.lock().expect("the messages not read yet").pop_front();
        message.map(Some).ok_or_else(|| "the fake has nothing more to say".to_owned())
    }
}

/// A Claude Code signed in with a Claude account, started for one turn, which says what it was
/// given to say once it is asked and keeps every message. A clone is the same Claude Code.
#[derive(Debug, Clone)]
pub struct FakeClaude {
    /// What it tells of once it is asked, in order.
    pub turn: Vec<Value>,
    /// Asked to stop as soon as it is asked, as when the person presses Stop during a turn.
    pub stopping: Option<Stop>,
    sent: Arc<Mutex<Vec<Value>>>,
    unread: Arc<Mutex<VecDeque<Value>>>,
}

impl FakeClaude {
    /// Writes `reply` as its result.
    pub fn replying(reply: &str) -> Self {
        Self::telling(vec![
            Self::init(),
            json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": reply }] } }),
            json!({ "type": "result", "subtype": "success", "is_error": false, "result": reply }),
        ])
    }

    /// Tells of these, in order, once it is asked.
    pub fn telling(turn: Vec<Value>) -> Self {
        Self {
            turn,
            stopping: None,
            sent: Arc::default(),
            unread: Arc::default(),
        }
    }

    /// What Claude Code says as it starts when it has nothing to act with and is paid by a plan.
    pub fn init() -> Value {
        json!({ "type": "system", "subtype": "init", "tools": [], "mcp_servers": [], "apiKeySource": "none" })
    }

    /// Every message it was sent, in order.
    pub fn sent(&self) -> Vec<Value> {
        self.sent.lock().expect("the record of messages").clone()
    }
}

impl Wire for FakeClaude {
    fn send(&mut self, message: &Value) -> Result<(), String> {
        self.sent.lock().expect("the record of messages").push(message.clone());
        self.unread
            .lock()
            .expect("the messages not read yet")
            .extend(self.turn.iter().cloned());
        if let Some(stop) = &self.stopping {
            stop.ask();
        }
        Ok(())
    }

    fn receive(&mut self, _wait: Duration) -> Result<Option<Value>, String> {
        let message = self.unread.lock().expect("the messages not read yet").pop_front();
        message.map(Some).ok_or_else(|| "the fake has nothing more to say".to_owned())
    }
}
