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
    /// `name as alias` (ADR 0116): the name this import binds instead.
    pub alias: Option<(String, Span)>,
}

impl ImportedName {
    /// The name the import binds here: its alias, else its own.
    pub fn bound(&self) -> &str {
        self.alias.as_ref().map_or(&self.name, |(a, _)| a)
    }

    /// Where the bound name is written.
    pub fn bound_span(&self) -> Span {
        self.alias.as_ref().map_or(self.span, |(_, s)| *s)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportDecl {
    pub path: ModulePath,
    pub selection: ImportSelection,
    pub span: Span,
    /// `import a.b as c` (ADR 0116): the name a whole-module import binds
    /// instead of its path's last segment.
    pub alias: Option<(String, Span)>,
}

impl ImportDecl {
    /// The name a whole-module import binds: its alias, else the last
    /// segment of its path.
    pub fn module_name(&self) -> String {
        match &self.alias {
            Some((a, _)) => a.clone(),
            None => {
                let path = self.path.qualified();
                path.rsplit('.').next().unwrap_or(&path).to_owned()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefinitionKind {
    Function,
    Type,
    /// `const NAME = value` (ADR 0116).
    Constant,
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
