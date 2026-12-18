//! Best-effort metadata from the application's Rust source. Never execute a
//! build script or a macro, and never expand a browser projection from Rust.
use crate::tooling::Buffers;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use syn::{GenericArgument, PathArguments, Type};

mod index;
use index::Index;

#[derive(Default, Debug)]
pub(crate) struct Resolvers {
    pub inputs: BTreeSet<PathBuf>,
    pub functions: BTreeMap<String, Field>,
    records: BTreeMap<String, BTreeMap<String, Field>>,
}

#[derive(Debug)]
pub(crate) struct Field {
    pub path: PathBuf,
    pub offset: usize,
    pub end: usize,
    pub ty: Ty,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ty {
    Named(String),
    List(Box<Ty>),
    Nullable(Box<Ty>),
    Unknown,
}

impl Ty {
    pub fn scalar(&self) -> Option<&'static str> {
        let Self::Named(name) = self else { return None };
        Some(match name.as_str() {
            "String" | "str" | "char" => "string",
            "bool" => "boolean",
            "i8" | "i16" | "i32" | "i64" | "isize" | "u8" | "u16" | "u32" | "u64" | "usize"
            | "f32" | "f64" => "number",
            _ => return None,
        })
    }
}

impl Resolvers {
    pub fn load(root: &Path) -> Self {
        Self::with_buffers(root, &Buffers::new())
    }

    pub fn with_buffers(root: &Path, buffers: &Buffers) -> Self {
        Index::load(&root.join("src"), buffers).finish()
    }

    #[cfg(test)]
    pub(crate) fn parse(path: PathBuf, text: &str) -> Self {
        let mut index = Index::default();
        index.file(
            "crate::sources",
            &path,
            Path::new("sources"),
            &Buffers::from([(path.clone(), text.into())]),
        );
        index.finish()
    }

    pub fn fields(&self, ty: &Ty) -> Option<&BTreeMap<String, Field>> {
        match ty {
            Ty::Nullable(inner) | Ty::List(inner) => self.fields(inner),
            Ty::Named(name) => self.records.get(name),
            Ty::Unknown => None,
        }
    }

    pub fn field(&self, ty: &Ty, name: &str) -> Option<&Field> {
        let record = self.fields(ty)?;
        record
            .get(name)
            .or_else(|| record.get(&crate::codegen::snake_plain(name)))
    }
}

impl Index {
    // Resolve in the defining module, including type parameters substituted
    // at an alias use. Cap recursion so an invalid edit cannot loop.
    fn ty(&self, module: &str, ty: &Type, result: bool) -> Ty {
        self.walk(
            module,
            ty,
            &BTreeMap::new(),
            &std::cell::Cell::new(64),
            result,
        )
    }
    fn walk(
        &self,
        module: &str,
        ty: &Type,
        vars: &BTreeMap<String, Ty>,
        fuel: &std::cell::Cell<usize>,
        result: bool,
    ) -> Ty {
        if fuel.get() == 0 {
            return Ty::Unknown;
        }
        fuel.set(fuel.get() - 1);
        let nested = |ty| self.walk(module, ty, vars, fuel, false);
        let path = match ty {
            Type::Reference(r) => return nested(&r.elem),
            Type::Paren(p) => return nested(&p.elem),
            Type::Slice(s) => return Ty::List(Box::new(nested(&s.elem))),
            Type::Array(s) => return Ty::List(Box::new(nested(&s.elem))),
            Type::Path(t) if t.qself.is_none() => &t.path,
            _ => return Ty::Unknown,
        };
        let Some(last) = path.segments.last() else {
            return Ty::Unknown;
        };
        if let Some(ident) = path.get_ident()
            && let Some(var) = vars.get(&ident.to_string())
        {
            return var.clone();
        }
        let name = self.resolve(module, path);
        let arguments: Vec<_> = match &last.arguments {
            PathArguments::None => vec![],
            PathArguments::AngleBracketed(args) => args
                .args
                .iter()
                .filter_map(|arg| match arg {
                    GenericArgument::Type(t) => Some(t),
                    _ => None,
                })
                .collect(),
            _ => return Ty::Unknown,
        };
        if let Some(alias) = self.aliases.get(&name) {
            let parameters = alias.generics.type_params();
            if alias.generics.type_params().count() != arguments.len() {
                return Ty::Unknown;
            }
            let bound = parameters
                .zip(arguments)
                .map(|(param, arg)| (param.ident.to_string(), nested(arg)))
                .collect();
            return self.walk(index::parent(&name), &alias.ty, &bound, fuel, result);
        }
        if self.records.contains_key(&name) && arguments.is_empty() && !self.opaque.contains(&name)
        {
            return Ty::Named(name);
        }
        let Some(inner) = arguments.first() else {
            let scalar = name
                .strip_prefix("std::primitive::")
                .or_else(|| name.strip_prefix("core::primitive::"))
                .unwrap_or(&name);
            let ty = Ty::Named(match scalar {
                "std::string::String" | "alloc::string::String" => "String".into(),
                _ => scalar.to_owned(),
            });
            return if ty.scalar().is_some() {
                ty
            } else {
                Ty::Unknown
            };
        };
        match name.as_str() {
            "Option" | "std::option::Option" | "core::option::Option" => {
                Ty::Nullable(Box::new(nested(inner)))
            }
            "Vec" | "std::vec::Vec" | "alloc::vec::Vec" => Ty::List(Box::new(nested(inner))),
            "Box" | "Arc" | "std::boxed::Box" | "alloc::boxed::Box" | "std::sync::Arc"
            | "alloc::sync::Arc" => nested(inner),
            "Result" | "std::result::Result" | "core::result::Result" if result => nested(inner),
            _ => Ty::Unknown,
        }
    }
}

#[cfg(test)]
mod tests;
