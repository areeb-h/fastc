//! The std declarations the compiler knows (ADR 0062 section 4): each a
//! typed identity, resolved once from the declarations std marks with
//! `builtin fn`, `= builtin` or `builtin type`, so nothing else in the
//! checker finds a std function or type by its name. Compile time only.
use super::*;

/// A std function the compiler writes, calls from what it writes, or
/// checks calls to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Known {
    UuidJson, UuidJsonValue, UuidJsonRefusal, UuidParamBytes, UuidParamText, UuidFromRow, RowUuid,
    Encode, EncodeFor, EncodeOnly, EncodeOnlyFor, JsonText, JsonKeys, JsonKeysFor, RefusedKeys, OptionFields, OptionHelp,
    FromNode, Decode, DecodeFor, FloatJson, Quote, BytesJson, ItemsJson, Wanted, ShownKeys, NodeInt,
    NodeFloat, NodeBool, NodeStr, NodeBytes, NodeArray, NodeOptional, NodeMap, NodeItems,
    NodeChecked, NodeRefused, NodeTag, NodeVariant, NodeKnownFields, NodeFields, NodeFieldOrNull, NodeField,
    NodeHas, ArrayJson, OptionalJson, MapJson, PresentJson, ArrayJsonFor, OptionalJsonFor,
    MapJsonFor, PresentJsonFor, ArrayOnlyJson, OptionalOnlyJson, ArrayOnlyJsonFor,
    OptionalOnlyJsonFor, PresentMembersJson, MembersJson, NodeI8, NodeI16, NodeI32, NodeByte,
    NodeU16, NodeU32, NodeU64, Json, ReadJson, JsonFor, Through, RouteThrough, RouteValue,
    RouteUnit, Cookie, Cors, SameOrigin, Allow, Denied, FileUnder, RoutePath, RouteBody, RouteBytes, RouteText,
    RoutePass, RouteJson, RouteJsonFor, RouteDone, RouteNoCookie, RouteNoBearer, RouteNoHeader,
    Mount, Flatten, RoutePathInt, RouteHeader, RouteCookie, RouteBearer, RouteQueryInts,
    RouteQueries, RouteQueryInt, RouteQueryFloat, RouteQueryBool, RouteQuery, Get, Post, Put, Patch,
    Delete, Query, Files, OpenApi, Serve, LogDebug, LogInfo, LogWarn, LogError,
    LogEnabled, LogSkip, Reveal, DecodeForm, DecodeFormFor, ReadForm, ReadFormFor, ActionRead,
    ActionReadFor, ReadValue, ReadInt, ReadFloat, ReadBool, ReadStr, ReadOptional, ReadArray, ReadTree,
    ReadOpen, ReadEmpty, ReadKey, ReadNext, ReadSeen, ReadMiss, ReadNeed, ReadChecked, ReadRefused, PlainEnd, ReadSkip, SkipStr, SkipOptional, SkipArray, ReadAll, ReadUnseen,
    MemoryAlloc, MemoryFree, MemoryToArray, MemorySize, ParMap, ParMapIndexed, ParTabulate, ParSum, ParReduce, ParMapReduce, ScratchMark, ScratchPush, ScratchTake,
    TaskCall, TaskLast, TaskResume, TaskCancel, TaskDue, TaskExpired, TaskWait, TaskCount,
    SqlBlock, ParamInt, ParamU64, ParamFloat, ParamBool, ParamText, ParamBlob, ParamNull,
    RefusedU64, RefusedFloat, Refused, FromRow, Shape, RowShape, ColumnIndex, ColumnOnly, RowNull, RowInt, RowRanged,
    RowFloat, RowBool, RowStr, RowBytes, SqlOne, SqlMaybe, SqlAll, SqlRows, RowsNext, SqlRun, SqlOpen, TxBegin, TxHandle, TxCommit, SqlKeyChanged,
    Generate, GenInt, GenFloat, GenBool, GenStr, GenArray, GenOptional, GenMap, GenVariant, GenLeave, GenDecimal, GenRead,
    NodeDecimal, NodeExact, ReadDecimal, ReadExact,
}

/// A std type the compiler knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum KnownType {
    Response, Request, Route, Cookie, Header, Bearer, AuthError, Body, Secret, Block, Uuid, Refusal,
}

/// Who writes a known function's body.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Implementation {
    /// `fn f(…) = builtin`: the compiler, for each type (derive.rs).
    Compiler,
    /// `builtin fn f(…) { … }`: std, in fastc.
    Std,
}

/// A known function: its identity, std module, name, parameter count,
/// and who writes it.
struct Entry(Known, &'static str, &'static str, usize, Implementation);

use Implementation::{Compiler, Std};

const FUNCTIONS: [Entry; 239] = [
    Entry(Known::Generate, "property", "generate", 0, Compiler),
    Entry(Known::GenInt, "property", "gen_int", 2, Std),
    Entry(Known::GenFloat, "property", "gen_float", 0, Std),
    Entry(Known::GenBool, "property", "gen_bool", 0, Std),
    Entry(Known::GenStr, "property", "gen_str", 0, Std),
    Entry(Known::GenArray, "property", "gen_array", 0, Std),
    Entry(Known::GenOptional, "property", "gen_optional", 0, Std),
    Entry(Known::GenMap, "property", "gen_map", 0, Std),
    Entry(Known::GenVariant, "property", "gen_variant", 2, Std),
    Entry(Known::GenLeave, "property", "gen_leave", 1, Std),
    Entry(Known::GenDecimal, "property", "gen_decimal", 2, Std),
    Entry(Known::GenRead, "property", "gen_read", 1, Std),
    Entry(Known::Encode, "json", "encode", 1, Compiler),
    Entry(Known::EncodeFor, "json", "encode_for", 2, Compiler),
    Entry(Known::EncodeOnly, "json", "encode_only", 2, Compiler),
    Entry(Known::EncodeOnlyFor, "json", "encode_only_for", 3, Compiler),
    Entry(Known::JsonText, "json", "json_text", 1, Compiler),
    Entry(Known::JsonKeys, "json", "json_keys", 1, Compiler),
    Entry(Known::JsonKeysFor, "json", "json_keys_for", 2, Compiler),
    Entry(Known::RefusedKeys, "json", "refused_keys", 2, Compiler),
    Entry(Known::OptionFields, "process", "option_fields", 1, Compiler),
    Entry(Known::OptionHelp, "process", "option_help", 1, Compiler),
    Entry(Known::FromNode, "json", "from_node", 1, Compiler),
    Entry(Known::ReadValue, "json", "read_value", 3, Compiler),
    Entry(Known::ReadInt, "json", "read_int", 3, Std),
    Entry(Known::ReadFloat, "json", "read_float", 3, Std),
    Entry(Known::ReadDecimal, "json", "read_decimal", 3, Std),
    Entry(Known::ReadExact, "json", "read_exact", 3, Std),
    Entry(Known::NodeDecimal, "json", "node_decimal", 1, Std),
    Entry(Known::NodeExact, "json", "node_exact", 4, Std),
    Entry(Known::ReadBool, "json", "read_bool", 3, Std),
    Entry(Known::ReadStr, "json", "read_str", 3, Std),
    Entry(Known::ReadOptional, "json", "read_optional", 3, Std),
    Entry(Known::ReadArray, "json", "read_array", 3, Std),
    Entry(Known::ReadTree, "json", "read_tree", 3, Std),
    Entry(Known::ReadOpen, "json", "read_open", 3, Std),
    Entry(Known::ReadEmpty, "json", "read_empty", 2, Std),
    Entry(Known::ReadKey, "json", "read_key", 2, Std),
    Entry(Known::ReadNext, "json", "read_next", 2, Std),
    Entry(Known::ReadSeen, "json", "read_seen", 2, Std),
    Entry(Known::ReadMiss, "json", "read_miss", 1, Std),
    Entry(Known::ReadNeed, "json", "read_need", 2, Std),
    Entry(Known::ReadChecked, "json", "read_checked", 3, Std),
    Entry(Known::ReadRefused, "json", "read_refused", 3, Std),
    Entry(Known::PlainEnd, "json", "plain_end", 2, Compiler),
    Entry(Known::ReadSkip, "json", "read_skip", 4, Compiler),
    Entry(Known::SkipStr, "json", "skip_str", 3, Std),
    Entry(Known::SkipOptional, "json", "skip_optional", 4, Std),
    Entry(Known::SkipArray, "json", "skip_array", 4, Std),
    Entry(Known::ReadAll, "json", "read_all", 3, Std),
    Entry(Known::ReadUnseen, "json", "read_unseen", 2, Std),
    Entry(Known::Decode, "json", "decode", 1, Std),
    Entry(Known::DecodeFor, "json", "decode_for", 2, Std),
    Entry(Known::DecodeForm, "json", "decode_form", 1, Std),
    Entry(Known::DecodeFormFor, "json", "decode_form_for", 2, Std),
    Entry(Known::FloatJson, "json", "float_json", 1, Std),
    Entry(Known::Quote, "json", "quote", 1, Std),
    Entry(Known::BytesJson, "json", "bytes_json", 1, Std),
    Entry(Known::ItemsJson, "json", "items_json", 1, Std),
    Entry(Known::Wanted, "json", "wanted", 2, Std),
    Entry(Known::ShownKeys, "json", "shown_keys", 1, Std),
    Entry(Known::NodeInt, "json", "node_int", 1, Std),
    Entry(Known::NodeFloat, "json", "node_float", 1, Std),
    Entry(Known::NodeBool, "json", "node_bool", 1, Std),
    Entry(Known::NodeStr, "json", "node_str", 1, Std),
    Entry(Known::NodeBytes, "json", "node_bytes", 1, Std),
    Entry(Known::NodeArray, "json", "node_array", 1, Std),
    Entry(Known::NodeOptional, "json", "node_optional", 1, Std),
    Entry(Known::NodeMap, "json", "node_map", 1, Std),
    Entry(Known::NodeItems, "json", "node_items", 2, Std),
    Entry(Known::NodeChecked, "json", "node_checked", 3, Std),
    Entry(Known::NodeRefused, "json", "node_refused", 3, Std),
    Entry(Known::NodeTag, "json", "node_tag", 1, Std),
    Entry(Known::NodeVariant, "json", "node_variant", 2, Std),
    Entry(Known::NodeKnownFields, "json", "node_known_fields", 2, Std),
    Entry(Known::NodeFields, "json", "node_fields", 1, Std),
    Entry(Known::NodeFieldOrNull, "json", "node_field_or_null", 3, Std),
    Entry(Known::NodeField, "json", "node_field", 3, Std),
    Entry(Known::NodeHas, "json", "node_has", 2, Std),
    Entry(Known::ArrayJson, "json", "array_json", 1, Std),
    Entry(Known::OptionalJson, "json", "optional_json", 1, Std),
    Entry(Known::MapJson, "json", "map_json", 1, Std),
    Entry(Known::PresentJson, "json", "present_json", 1, Std),
    Entry(Known::ArrayJsonFor, "json", "array_json_for", 2, Std),
    Entry(Known::OptionalJsonFor, "json", "optional_json_for", 2, Std),
    Entry(Known::MapJsonFor, "json", "map_json_for", 2, Std),
    Entry(Known::PresentJsonFor, "json", "present_json_for", 2, Std),
    Entry(Known::ArrayOnlyJson, "json", "array_only_json", 2, Std),
    Entry(Known::OptionalOnlyJson, "json", "optional_only_json", 2, Std),
    Entry(Known::ArrayOnlyJsonFor, "json", "array_only_json_for", 3, Std),
    Entry(Known::OptionalOnlyJsonFor, "json", "optional_only_json_for", 3, Std),
    Entry(Known::PresentMembersJson, "json", "present_members_json", 1, Std),
    Entry(Known::MembersJson, "json", "members_json", 1, Std),
    Entry(Known::NodeI8, "json", "node_i8", 1, Std),
    Entry(Known::NodeI16, "json", "node_i16", 1, Std),
    Entry(Known::NodeI32, "json", "node_i32", 1, Std),
    Entry(Known::NodeByte, "json", "node_byte", 1, Std),
    Entry(Known::NodeU16, "json", "node_u16", 1, Std),
    Entry(Known::NodeU32, "json", "node_u32", 1, Std),
    Entry(Known::NodeU64, "json", "node_u64", 1, Std),
    Entry(Known::Json, "http", "json", 3, Std),
    Entry(Known::ReadJson, "http", "json", 1, Std),
    Entry(Known::ReadForm, "http", "form", 1, Std),
    Entry(Known::ReadFormFor, "http", "form_for", 2, Std),
    Entry(Known::ActionRead, "action", "read", 3, Std),
    Entry(Known::ActionReadFor, "action", "read_for", 4, Std),
    Entry(Known::JsonFor, "http", "json_for", 4, Std),
    Entry(Known::Through, "http", "through", 2, Std),
    Entry(Known::RouteThrough, "http", "route_through", 5, Std),
    Entry(Known::RouteValue, "http", "route_value", 4, Std),
    Entry(Known::RouteUnit, "http", "route_unit", 4, Std),
    Entry(Known::Cookie, "http", "cookie", 10, Std),
    Entry(Known::Allow, "http", "allow", 2, Std),
    Entry(Known::Cors, "http", "cors", 3, Std),
    Entry(Known::SameOrigin, "http", "same_origin", 1, Std),
    Entry(Known::Denied, "http", "denied", 2, Std),
    Entry(Known::FileUnder, "http", "file_under", 2, Std),
    Entry(Known::RoutePath, "http", "route_path", 2, Std),
    Entry(Known::RouteBody, "http", "route_body", 3, Std),
    Entry(Known::RouteBytes, "http", "route_bytes", 1, Std),
    Entry(Known::RouteText, "http", "route_text", 1, Std),
    Entry(Known::RoutePass, "http", "route_pass", 5, Std),
    Entry(Known::RouteJson, "http", "route_json", 1, Std),
    Entry(Known::RouteJsonFor, "http", "route_json_for", 2, Std),
    Entry(Known::RouteDone, "http", "route_done", 0, Std),
    Entry(Known::RouteNoCookie, "http", "route_no_cookie", 0, Std),
    Entry(Known::RouteNoBearer, "http", "route_no_bearer", 0, Std),
    Entry(Known::RouteNoHeader, "http", "route_no_header", 0, Std),
    Entry(Known::Mount, "http", "mount", 2, Std),
    Entry(Known::Flatten, "http", "flatten", 1, Std),
    Entry(Known::RoutePathInt, "http", "route_path_int", 2, Std),
    Entry(Known::RouteHeader, "http", "route_header", 2, Std),
    Entry(Known::RouteCookie, "http", "route_cookie", 2, Std),
    Entry(Known::RouteBearer, "http", "route_bearer", 2, Std),
    Entry(Known::RouteQueryInts, "http", "route_query_ints", 2, Std),
    Entry(Known::RouteQueries, "http", "route_queries", 2, Std),
    Entry(Known::RouteQueryInt, "http", "route_query_int", 2, Std),
    Entry(Known::RouteQueryFloat, "http", "route_query_float", 2, Std),
    Entry(Known::RouteQueryBool, "http", "route_query_bool", 2, Std),
    Entry(Known::RouteQuery, "http", "route_query", 2, Std),
    Entry(Known::OpenApi, "http", "openapi", 3, Compiler),
    Entry(Known::Serve, "http", "serve", 11, Std),
    Entry(Known::Reveal, "secret", "reveal", 1, Std),
    Entry(Known::SqlBlock, "sql", "sql_block", 4, Std),
    Entry(Known::ParamInt, "sql", "param_int", 1, Std),
    Entry(Known::ParamU64, "sql", "param_u64", 1, Std),
    Entry(Known::ParamFloat, "sql", "param_float", 1, Std),
    Entry(Known::ParamBool, "sql", "param_bool", 1, Std),
    Entry(Known::ParamText, "sql", "param_text", 1, Std),
    Entry(Known::ParamBlob, "sql", "param_blob", 1, Std),
    Entry(Known::ParamNull, "sql", "param_null", 0, Std),
    Entry(Known::RefusedU64, "sql", "refused_u64", 2, Std),
    Entry(Known::RefusedFloat, "sql", "refused_float", 2, Std),
    Entry(Known::Refused, "sql", "refused", 1, Std),
    Entry(Known::FromRow, "sqlite", "from_row", 1, Compiler),
    Entry(Known::Shape, "sqlite", "shape", 1, Compiler),
    Entry(Known::RowShape, "sqlite", "row_shape", 2, Std),
    Entry(Known::ColumnIndex, "sqlite", "column_index", 3, Std),
    Entry(Known::ColumnOnly, "sqlite", "column_only", 1, Std),
    Entry(Known::RowNull, "sqlite", "row_null", 2, Std),
    Entry(Known::RowInt, "sqlite", "row_int", 3, Std),
    Entry(Known::RowRanged, "sqlite", "row_ranged", 6, Std),
    Entry(Known::RowFloat, "sqlite", "row_float", 3, Std),
    Entry(Known::RowBool, "sqlite", "row_bool", 3, Std),
    Entry(Known::RowStr, "sqlite", "row_str", 3, Std),
    Entry(Known::RowBytes, "sqlite", "row_bytes", 3, Std),
    Entry(Known::RowUuid, "sqlite", "row_uuid", 3, Std),
    Entry(Known::SqlOne, "sqlite", "one", 2, Std),
    Entry(Known::SqlMaybe, "sqlite", "maybe", 2, Std),
    Entry(Known::SqlAll, "sqlite", "all", 2, Std),
    Entry(Known::SqlRows, "sqlite", "rows", 2, Std),
    Entry(Known::SqlRun, "sqlite", "run", 3, Std),
    Entry(Known::SqlOpen, "sqlite", "open", 2, Std),
    Entry(Known::TxBegin, "sqlite", "tx_begin", 4, Std),
    Entry(Known::TxHandle, "sqlite", "tx_handle", 1, Std),
    Entry(Known::TxCommit, "sqlite", "tx_commit", 1, Std),
    Entry(Known::SqlKeyChanged, "sqlite", "key_changed", 2, Std),
    Entry(Known::RowsNext, "sqlite", "rows_next", 1, Std),
    Entry(Known::FromRow, "postgres", "from_row", 1, Compiler),
    Entry(Known::Shape, "postgres", "shape", 1, Compiler),
    Entry(Known::RowShape, "postgres", "row_shape", 2, Std),
    Entry(Known::ColumnIndex, "postgres", "column_index", 3, Std),
    Entry(Known::ColumnOnly, "postgres", "column_only", 1, Std),
    Entry(Known::RowNull, "postgres", "row_null", 2, Std),
    Entry(Known::RowInt, "postgres", "row_int", 3, Std),
    Entry(Known::RowRanged, "postgres", "row_ranged", 6, Std),
    Entry(Known::RowFloat, "postgres", "row_float", 3, Std),
    Entry(Known::RowBool, "postgres", "row_bool", 3, Std),
    Entry(Known::RowStr, "postgres", "row_str", 3, Std),
    Entry(Known::RowBytes, "postgres", "row_bytes", 3, Std),
    Entry(Known::RowUuid, "postgres", "row_uuid", 3, Std),
    Entry(Known::SqlOne, "postgres", "one", 2, Std),
    Entry(Known::SqlMaybe, "postgres", "maybe", 2, Std),
    Entry(Known::SqlAll, "postgres", "all", 2, Std),
    Entry(Known::SqlRun, "postgres", "run", 3, Std),
    Entry(Known::SqlOpen, "postgres", "connect", 3, Std),
    Entry(Known::TxBegin, "postgres", "tx_begin", 4, Std),
    Entry(Known::TxHandle, "postgres", "tx_handle", 1, Std),
    Entry(Known::TxCommit, "postgres", "tx_commit", 1, Std),
    Entry(Known::MemoryAlloc, "memory", "alloc", 2, Compiler),
    Entry(Known::MemoryFree, "memory", "free", 1, Compiler),
    Entry(Known::MemoryToArray, "memory", "to_array", 1, Compiler),
    Entry(Known::MemorySize, "memory", "size", 1, Compiler),
    Entry(Known::ParMap, "par", "map", 4, Compiler),
    Entry(Known::ParMapIndexed, "par", "map_indexed", 4, Compiler),
    Entry(Known::ParTabulate, "par", "tabulate", 4, Compiler),
    Entry(Known::ParSum, "par", "sum", 2, Compiler),
    Entry(Known::ParReduce, "par", "reduce", 5, Compiler),
    Entry(Known::ParMapReduce, "par", "map_reduce", 6, Compiler),
    Entry(Known::ScratchMark, "json", "scratch_mark", 0, Compiler),
    Entry(Known::ScratchPush, "json", "scratch_push", 1, Compiler),
    Entry(Known::ScratchTake, "json", "scratch_take", 2, Compiler),
    Entry(Known::TaskCall, "http", "task_call", 5, Compiler),
    Entry(Known::TaskLast, "http", "task_last", 0, Compiler),
    Entry(Known::TaskResume, "http", "task_resume", 2, Compiler),
    Entry(Known::TaskCancel, "http", "task_cancel", 1, Compiler),
    Entry(Known::TaskExpired, "http", "task_expired", 1, Compiler),
    Entry(Known::TaskDue, "http", "task_due", 0, Compiler),
    Entry(Known::TaskWait, "http", "task_wait_us", 0, Compiler),
    Entry(Known::TaskCount, "http", "task_count", 0, Compiler),
    Entry(Known::LogDebug, "log", "debug", 2, Compiler),
    Entry(Known::LogInfo, "log", "info", 2, Compiler),
    Entry(Known::LogWarn, "log", "warn", 2, Compiler),
    Entry(Known::LogError, "log", "error", 2, Compiler),
    Entry(Known::LogEnabled, "log", "enabled", 2, Std),
    Entry(Known::LogSkip, "log", "skip", 0, Std),
    Entry(Known::Get, "http", "get", 2, Std),
    Entry(Known::Post, "http", "post", 2, Std),
    Entry(Known::Put, "http", "put", 2, Std),
    Entry(Known::Patch, "http", "patch", 2, Std),
    Entry(Known::Delete, "http", "delete", 2, Std),
    Entry(Known::Query, "http", "query", 2, Std),
    Entry(Known::Files, "http", "files", 3, Std),
    Entry(Known::UuidJson, "uuid", "json_quoted", 1, Std),
    Entry(Known::UuidJsonValue, "uuid", "json_value", 1, Std),
    Entry(Known::UuidJsonRefusal, "uuid", "json_refusal", 1, Std),
    Entry(Known::UuidParamBytes, "uuid", "param_bytes", 1, Std),
    Entry(Known::UuidParamText, "uuid", "param_text", 1, Std),
    Entry(Known::UuidFromRow, "uuid", "row_value", 1, Std),
];

const TYPES: [(KnownType, &str, &str); 12] = [
    (KnownType::Response, "http", "Response"),
    (KnownType::Request, "http", "Request"),
    (KnownType::Route, "http", "Route"),
    (KnownType::Cookie, "http", "Cookie"),
    (KnownType::Header, "http", "Header"),
    (KnownType::Bearer, "http", "Bearer"),
    (KnownType::Secret, "secret", "Secret"),
    (KnownType::Block, "memory", "Block"),
    (KnownType::AuthError, "http", "AuthError"),
    (KnownType::Body, "http", "Body"),
    (KnownType::Uuid, "uuid", "Uuid"),
    (KnownType::Refusal, "json", "Refusal"),
];

/// The method a route function stands for.
pub(crate) fn method(k: Known) -> Option<&'static str> {
    Some(match k {
        Known::Get | Known::Files => "GET",
        Known::Post => "POST",
        Known::Put => "PUT",
        Known::Patch => "PATCH",
        Known::Delete => "DELETE",
        Known::Query => "QUERY",
        _ => return None,
    })
}

/// std.json's reader of an integer of width `f`.
pub(crate) fn node_fixed(f: Fixed) -> Known {
    match f {
        Fixed::I8 => Known::NodeI8,
        Fixed::I16 => Known::NodeI16,
        Fixed::I32 => Known::NodeI32,
        Fixed::Byte => Known::NodeByte,
        Fixed::U16 => Known::NodeU16,
        Fixed::U32 => Known::NodeU32,
        Fixed::U64 => Known::NodeU64,
    }
}

/// A module's declarations, for resolving: its std name, if it's a std
/// module, its functions with their indices and its types with theirs.
pub(crate) struct Declared<'a> {
    pub module: usize,
    pub std: Option<&'a str>,
    pub fns: Vec<(usize, &'a ast::FnDecl)>,
    pub types: Vec<(usize, &'a ast::TypeDecl)>,
}

impl Checker<'_> {
    /// Resolves each module's marked declarations to their identities,
    /// refusing marks outside std, marks the registry lacks or disagrees
    /// with, and registry entries a loaded std module doesn't mark.
    pub(crate) fn resolve_builtins(&mut self, modules: &[Declared]) {
        let saved = self.current_module;
        for m in modules {
            self.current_module = m.module;
            for &(idx, f) in &m.fns {
                let Some(mark) = f.builtin else { continue };
                let Some(std) = m.std else {
                    self.err(mark.span(), "only the standard library declares `builtin` functions", "remove `builtin`: this is an ordinary function");
                    continue;
                };
                let Some(e) = FUNCTIONS.iter().find(|e| e.1 == std && e.2 == f.name && e.3 == f.params.len()) else {
                    self.err(mark.span(), format!("the compiler knows no `{}` with {} parameters in std.{std}", f.name, f.params.len()), "add it to crates/check/src/builtins.rs, or remove `builtin`");
                    continue;
                };
                let compiler = matches!(mark, ast::BuiltinMark::Compiler(_));
                if compiler != (e.4 == Compiler) {
                    let want = if e.4 == Compiler { format!("fn {}(…) = builtin", f.name) } else { format!("builtin fn {}(…) {{ … }}", f.name) };
                    self.err(mark.span(), format!("std.{std}'s `{}` is declared `{want}` in the compiler's registry", f.name), "make the declaration and crates/check/src/builtins.rs agree");
                    continue;
                }
                self.known_fns.insert(idx, e.0);
                self.known_idx.entry(e.0).or_insert(idx);
                self.known_in.insert((e.0, m.module), idx);
                self.known_std.insert(idx, e.1);
            }
            for &(id, t) in &m.types {
                let Some(span) = t.builtin else { continue };
                let found = m.std.and_then(|std| TYPES.iter().find(|(_, module, name)| *module == std && *name == t.name));
                match (m.std, found) {
                    (None, _) => self.err(span, "only the standard library declares `builtin` types", "remove `builtin`: this is an ordinary type"),
                    (Some(std), None) => self.err(span, format!("the compiler knows no type `{}` in std.{std}", t.name), "add it to crates/check/src/builtins.rs, or remove `builtin`"),
                    (_, Some(&(k, _, _))) => {
                        self.known_types.insert(k, id);
                        // Shown as its canonical text by std.uuid's C
                        // (ADR 0100), in print, interpolation and logs.
                        if k == KnownType::Uuid {
                            self.types[id].show = Some("fastc_uuid_show".into());
                            self.types[id].ordered = true;
                        }
                    }
                }
            }
            let Some(std) = m.std else { continue };
            let unmarked: Vec<&Entry> = FUNCTIONS.iter().filter(|e| e.1 == std && !self.known_in.contains_key(&(e.0, m.module))).collect();
            for e in unmarked {
                self.err(Span::default(), format!("std.{std}'s `{}` isn't marked `builtin`, which the compiler needs", e.2), "mark it, or remove it from crates/check/src/builtins.rs");
            }
            let unmarked: Vec<&(KnownType, &str, &str)> = TYPES.iter().filter(|(k, module, _)| *module == std && !self.known_types.contains_key(k)).collect();
            for (k, _, name) in unmarked {
                self.err(Span::default(), format!("std.{std}'s type `{name}` isn't marked `builtin`, which the compiler needs"), format!("{k:?} is in crates/check/src/builtins.rs"));
            }
        }
        self.current_module = saved;
    }

    /// The declaration known as `k`, when its module is loaded.
    pub(crate) fn known(&self, k: Known) -> Option<usize> {
        self.known_idx.get(&k).copied()
    }

    /// The declaration known as `k` in std module `engine` (`sqlite`,
    /// `postgres`), when that module is loaded.
    pub(crate) fn known_for(&self, k: Known, engine: &str) -> Option<usize> {
        self.known_in.iter().find(|(&(key, _), &idx)| key == k && self.known_std.get(&idx) == Some(&engine)).map(|(_, &idx)| idx)
    }

    /// Whether `t` is the handle (`Db`) of std module `engine`'s database
    /// engine: the type its `open` or `connect` gives.
    pub(crate) fn is_engine_handle(&self, t: &Ty, engine: &str) -> bool {
        self.known_in.iter().any(|(&(k, _), &idx)| k == Known::SqlOpen && self.known_std.get(&idx) == Some(&engine) && &self.sigs[idx].ret == t)
    }

    /// Whether function `idx` is the one known as `k`.
    pub(crate) fn is_known(&self, idx: usize, k: Known) -> bool {
        self.known_fns.get(&idx) == Some(&k)
    }

    /// What function `idx` is known as.
    pub(crate) fn known_as(&self, idx: usize) -> Option<Known> {
        self.known_fns.get(&idx).copied()
    }

    /// Whether `t` is the type known as `k`, with any type arguments.
    pub(crate) fn is_known_type(&self, t: &Ty, k: KnownType) -> bool {
        matches!(t, Ty::Record(r) | Ty::Sum(r) if self.known_types.get(&k) == Some(&r.id))
    }

    /// The type known as `k`, when its module is loaded.
    pub(crate) fn known_type(&self, k: KnownType) -> Option<usize> {
        self.known_types.get(&k).copied()
    }

    /// A call to the function known as `k`, or an error value when its
    /// module isn't loaded, which the caller has already reported.
    pub(crate) fn known_call(&self, k: Known, args: Vec<HExpr>, ty: Ty) -> HExpr {
        match self.known(k) {
            Some(i) => HExpr { kind: HExprKind::Call(i, args), ty },
            None => HExpr { kind: HExprKind::Int(0), ty: Ty::Error },
        }
    }

    /// The type known as `k`, without type arguments.
    pub(crate) fn known_ty(&self, k: KnownType) -> Option<Ty> {
        self.known_type(k).map(|id| self.user_ty(id))
    }

    /// The generic type known as `k`, with `args`.
    pub(crate) fn known_ty_with(&self, k: KnownType, args: Vec<Ty>) -> Option<Ty> {
        self.known_type(k).map(|id| self.user_ty_with(id, args))
    }

    /// Whether this is the module declaring the type known as `k`.
    pub(crate) fn declares(&self, k: KnownType) -> bool {
        self.known_type(k).is_some_and(|id| self.type_modules.get(id) == Some(&self.current_module))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastc_syntax::std_library::STD_SOURCES;

    /// Every registry entry is marked in the embedded std with its form
    /// and parameter count, and every marked declaration is an entry.
    #[test]
    fn the_registry_and_std_agree() {
        let mut seen = Vec::new();
        for (name, src) in STD_SOURCES {
            let (program, _, errors) = fastc_syntax::parser::parse_module(src);
            assert!(errors.is_empty(), "std.{name}: {errors:?}");
            for f in program.fns.iter().filter(|f| f.builtin.is_some()) {
                let e = FUNCTIONS.iter().find(|e| e.1 == *name && e.2 == f.name && e.3 == f.params.len())
                    .unwrap_or_else(|| panic!("std.{name}'s `{}` is marked but not in the registry", f.name));
                assert_eq!(matches!(f.builtin, Some(ast::BuiltinMark::Compiler(_))), e.4 == Compiler, "std.{name}'s `{}` has the wrong form", f.name);
                seen.push(e.0);
            }
            for t in program.types.iter().filter(|t| t.builtin.is_some()) {
                assert!(TYPES.iter().any(|(_, m, n)| m == name && *n == t.name), "std.{name}'s type `{}` is marked but not in the registry", t.name);
            }
            for (_, _, n) in TYPES.iter().filter(|(_, m, _)| m == name) {
                assert!(program.types.iter().any(|t| t.name == *n && t.builtin.is_some()), "std.{name}'s type `{n}` isn't marked");
            }
        }
        for e in &FUNCTIONS {
            assert!(seen.contains(&e.0), "{:?} isn't marked in std.{}", e.0, e.1);
        }
    }

    /// The checker port's copy of the registry (compiler/check/known.fc,
    /// ADR 0097 section 24) lists the same entries in the same order.
    #[test]
    fn the_port_has_the_registry() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../compiler/check/known.fc");
        let port = std::fs::read_to_string(path).expect("compiler/check/known.fc");
        let fns: Vec<String> = FUNCTIONS.iter().map(|e| format!(
            "KnownFn(known: \"{:?}\", module: \"{}\", name: \"{}\", params: {}, compiler: {})", e.0, e.1, e.2, e.3, e.4 == Compiler)).collect();
        let types: Vec<String> = TYPES.iter().map(|(k, m, n)| format!("KnownType(known: \"{k:?}\", module: \"{m}\", name: \"{n}\")")).collect();
        // Each entry as one line, however the formatter wrapped it.
        let flat = port.split_whitespace().collect::<Vec<_>>().join(" ").replace("( ", "(").replace(" )", ")").replace(", )", ")");
        let listed = |prefix: &str| -> Vec<String> {
            flat.split(prefix).skip(1).filter(|e| e.starts_with("known: \"")).map(|e| format!("{prefix}{}", &e[..=e.find(')').expect("an entry ends")])).collect()
        };
        assert_eq!(listed("KnownFn("), fns, "compiler/check/known.fc's functions differ from FUNCTIONS");
        assert_eq!(listed("KnownType("), types, "compiler/check/known.fc's types differ from TYPES");
    }

    // The port takes the first entry that matches; no entry may shadow another.
    #[test]
    fn no_entry_repeats() {
        let mut seen = std::collections::HashSet::new();
        for e in &FUNCTIONS { assert!(seen.insert((e.1, e.2, e.3)), "std.{}'s `{}` with {} parameters is registered twice", e.1, e.2, e.3); }
        let mut seen = std::collections::HashSet::new();
        for (_, m, n) in &TYPES { assert!(seen.insert((*m, *n)), "std.{m}'s type `{n}` is registered twice"); }
    }
}
