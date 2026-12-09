//! Module declaration metadata, independent of name resolution.
use crate::{diag::Span, module_path::ModulePath};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportSelection {
    Module,
    Names(Vec<ImportedName>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedName {
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportDecl {
    pub path: ModulePath,
    pub selection: ImportSelection,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefinitionKind {
    Function,
    Type,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportDecl {
    pub kind: DefinitionKind,
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleDeclarations {
    pub imports: Vec<ImportDecl>,
    pub exports: Vec<ExportDecl>,
}
