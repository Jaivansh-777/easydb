use crate::value::Value;

pub type Path = Vec<String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareOp {
    Is,
    IsNot,
    Greater,
    AtLeast,
    Less,
    AtMost,
    /// Text search that ignores case, or membership in a list.
    Contains,
    StartsWith,
    EndsWith,
    OneOf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    Compare {
        path: Path,
        op: CompareOp,
        value: Value,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SortKey {
    pub path: Path,
    pub descending: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GetQuery {
    pub collection: String,
    /// Empty means every field.
    pub select: Vec<Path>,
    pub filter: Option<Expr>,
    pub sort: Vec<SortKey>,
    pub limit: Option<usize>,
    pub offset: usize,
    /// Continue after this id. Only valid without a sort.
    pub after: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    Get(GetQuery),
    Count {
        collection: String,
        filter: Option<Expr>,
    },
    Add {
        collection: String,
        records: Vec<Value>,
    },
    Update {
        collection: String,
        filter: Option<Expr>,
        set: Vec<(Path, Value)>,
        unset: Vec<Path>,
    },
    Delete {
        collection: String,
        filter: Option<Expr>,
    },
}

impl Statement {
    pub fn collection(&self) -> &str {
        match self {
            Statement::Get(q) => &q.collection,
            Statement::Count { collection, .. }
            | Statement::Add { collection, .. }
            | Statement::Update { collection, .. }
            | Statement::Delete { collection, .. } => collection,
        }
    }
    pub fn collection_mut(&mut self) -> &mut String {
        match self {
            Statement::Get(q) => &mut q.collection,
            Statement::Count { collection, .. }
            | Statement::Add { collection, .. }
            | Statement::Update { collection, .. }
            | Statement::Delete { collection, .. } => collection,
        }
    }
    pub fn is_write(&self) -> bool {
        !matches!(self, Statement::Get(_) | Statement::Count { .. })
    }
    pub fn filter(&self) -> Option<&Expr> {
        match self {
            Statement::Get(q) => q.filter.as_ref(),
            Statement::Add { .. } => None,
            Statement::Count { filter, .. }
            | Statement::Update { filter, .. }
            | Statement::Delete { filter, .. } => filter.as_ref(),
        }
    }
}

impl Expr {
    pub fn by_id(id: &str) -> Expr {
        Expr::Compare {
            path: vec!["id".into()],
            op: CompareOp::Is,
            value: Value::String(id.into()),
        }
    }
    /// The id when this filter is exactly `id is "..."`.
    pub fn exact_id(&self) -> Option<&str> {
        match self {
            Expr::Compare {
                path,
                op: CompareOp::Is,
                value: Value::String(id),
            } if path.len() == 1 && path[0] == "id" => Some(id),
            _ => None,
        }
    }
}
