//! Single-message JSON-RPC 2.0 server envelope (LSP does not use batches).
use super::protocol_json::Json;
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub id: Option<Json>,
    pub method: String,
    pub params: Option<Json>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RpcError {
    InvalidRequest,
    InvalidParams,
    MethodNotFound,
    ParseError,
    InternalError,
    ServerNotInitialized,
}

impl RpcError {
    fn details(&self) -> (i32, &'static str) {
        match self {
            Self::ServerNotInitialized => (-32002, "Server not initialized"),
            Self::ParseError => (-32700, "Parse error"),
            Self::InvalidRequest => (-32600, "Invalid Request"),
            Self::MethodNotFound => (-32601, "Method not found"),
            Self::InvalidParams => (-32602, "Invalid params"),
            Self::InternalError => (-32603, "Internal error"),
        }
    }
}

impl Request {
    pub fn parse(value: Json) -> Result<Self, RpcError> {
        let Json::Object(mut fields) = value else { return Err(RpcError::InvalidRequest); };
        if fields.remove("jsonrpc") != Some(Json::String("2.0".into())) {
            return Err(RpcError::InvalidRequest);
        }
        let Some(Json::String(method)) = fields.remove("method") else {
            return Err(RpcError::InvalidRequest);
        };
        let id = fields.remove("id");
        if !matches!(id, None | Some(Json::String(_) | Json::Number(_) | Json::Null))
            || fields.contains_key("result") || fields.contains_key("error") {
            return Err(RpcError::InvalidRequest);
        }
        let params = fields.remove("params");
        if !matches!(params, None | Some(Json::Object(_) | Json::Array(_))) {
            return Err(RpcError::InvalidParams);
        }
        Ok(Self { id, method, params })
    }

    pub fn success(self, result: Json) -> Option<Json> {
        self.id.map(|id| response(id, "result", result))
    }

    pub fn failure(self, error: RpcError) -> Option<Json> {
        self.id.map(|id| error_response(id, error))
    }
}

fn response(id: Json, key: &str, value: Json) -> Json {
    Json::Object(BTreeMap::from([
        ("jsonrpc".into(), Json::String("2.0".into())),
        ("id".into(), id),
        (key.into(), value),
    ]))
}

pub fn error_response(id: Json, error: RpcError) -> Json {
    let (code, message) = error.details();
    response(id, "error", Json::Object(BTreeMap::from([
        ("code".into(), Json::Number(code.to_string())),
        ("message".into(), Json::String(message.into())),
    ])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol_json::{decode, encode};

    fn json(s: &str) -> Json { decode(s, 4096, 128).unwrap() }

    #[test]
    fn exact_ids_and_notification_suppression() {
        for id in ["9007199254740993", "\"abc\"", "null"] {
            let req = Request::parse(json(&format!(
                r#"{{"jsonrpc":"2.0","method":"test","id":{id},"params":[]}}"#))).unwrap();
            assert_eq!(req.method, "test");
            assert_eq!(req.params, Some(Json::Array(vec![])));
            let result = req.success(Json::Null).unwrap();
            assert_eq!(result, json(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":null}}"#)));
            assert!(encode(&result, 4096, 128).is_ok());
        }
        let notification = || Request::parse(json(r#"{"jsonrpc":"2.0","method":"test"}"#)).unwrap();
        assert!(notification().success(Json::Null).is_none());
        assert!(notification().failure(RpcError::MethodNotFound).is_none());
    }

    #[test]
    fn malformed_envelopes_and_error_codes() {
        for input in ["[]", "null", "{}", r#"{"jsonrpc":"1.0","method":"x"}"#,
            r#"{"jsonrpc":"2.0","method":1}"#,
            r#"{"jsonrpc":"2.0","method":"x","id":true}"#,
            r#"{"jsonrpc":"2.0","method":"x","result":null}"#] {
            assert_eq!(Request::parse(json(input)), Err(RpcError::InvalidRequest));
        }
        assert_eq!(Request::parse(json(r#"{"jsonrpc":"2.0","method":"x","params":1}"#)),
            Err(RpcError::InvalidParams));
        for (error, code, message) in [
            (RpcError::ParseError, -32700, "Parse error"),
            (RpcError::InvalidRequest, -32600, "Invalid Request"),
            (RpcError::MethodNotFound, -32601, "Method not found"),
            (RpcError::InvalidParams, -32602, "Invalid params"),
            (RpcError::InternalError, -32603, "Internal error"),
        ] {
            assert_eq!(error_response(Json::Null, error), json(&format!(
                r#"{{"jsonrpc":"2.0","id":null,"error":{{"code":{code},"message":"{message}"}}}}"#)));
        }
    }
}
