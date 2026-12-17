//! Best-effort metadata from the application's Rust source. Never execute a
//! build script or a macro, and never expand a browser projection from Rust.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use syn::{Fields, GenericArgument, Item, PathArguments, ReturnType, Type};

#[derive(Default, Debug)]
pub(crate) struct Resolvers {
    pub path: PathBuf,
    pub functions: BTreeMap<String, Field>,
    records: BTreeMap<String, BTreeMap<String, Field>>,
}

#[derive(Debug)]
pub(crate) struct Field {
    pub offset: usize,
    pub ty: Ty,
}
#[derive(Debug)]
pub(crate) enum Ty {
    Named(String),
    List(Box<Ty>),
    Nullable(Box<Ty>),
    Unknown,
}

impl Ty {
    fn parse(ty: &Type) -> Self {
        let path = match ty {
            Type::Reference(r) => return Self::parse(&r.elem),
            Type::Slice(s) => return Self::List(Box::new(Self::parse(&s.elem))),
            Type::Array(s) => return Self::List(Box::new(Self::parse(&s.elem))),
            Type::Path(t) => &t.path,
            _ => return Self::Unknown,
        };
        let Some(last) = path.segments.last() else {
            return Self::Unknown;
        };
        let name = last.ident.to_string();
        match &last.arguments {
            PathArguments::None => Self::Named(name),
            PathArguments::AngleBracketed(args) => {
                let Some(GenericArgument::Type(inner)) = args.args.first() else {
                    return Self::Unknown;
                };
                let inner = Self::parse(inner);
                match name.as_str() {
                    "Option" => Self::Nullable(Box::new(inner)),
                    "Vec" => Self::List(Box::new(inner)),
                    "Box" | "Arc" => inner,
                    _ => Self::Unknown,
                }
            }
            _ => Self::Unknown,
        }
    }
    fn result(ty: &Type) -> Self {
        if let Type::Path(t) = ty
            && let Some(last) = t.path.segments.last()
            && last.ident == "Result"
            && let PathArguments::AngleBracketed(args) = &last.arguments
            && let Some(GenericArgument::Type(inner)) = args.args.first()
        {
            return Self::parse(inner);
        }
        Self::parse(ty)
    }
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
        for name in ["src/sources.rs", "src/sources/mod.rs"] {
            let path = root.join(name);
            if let Ok(text) = std::fs::read_to_string(&path) {
                return Self::parse(path, &text);
            }
        }
        Self::default()
    }
    pub(crate) fn parse(path: PathBuf, text: &str) -> Self {
        let mut out = Self {
            path,
            ..Self::default()
        };
        let Ok(file) = syn::parse_file(text) else {
            return out;
        };
        let offset = |id: &syn::Ident| id.span().byte_range().start;
        for item in file.items {
            match item {
                Item::Fn(f)
                    if f.sig.asyncness.is_some()
                        && !matches!(f.vis, syn::Visibility::Inherited) =>
                {
                    let ReturnType::Type(_, ty) = &f.sig.output else {
                        continue;
                    };
                    out.functions.insert(
                        f.sig.ident.to_string(),
                        Field {
                            offset: offset(&f.sig.ident),
                            ty: Ty::result(ty),
                        },
                    );
                }
                Item::Struct(s) if !custom(&s.attrs) => {
                    let Fields::Named(fields) = s.fields else {
                        continue;
                    };
                    let mut record = BTreeMap::new();
                    for f in fields.named {
                        if custom(&f.attrs) {
                            continue;
                        }
                        let Some(id) = f.ident else { continue };
                        record.insert(
                            id.to_string().trim_start_matches("r#").to_owned(),
                            Field {
                                offset: offset(&id),
                                ty: Ty::parse(&f.ty),
                            },
                        );
                    }
                    out.records.insert(s.ident.to_string(), record);
                }
                _ => {}
            }
        }
        out
    }
    pub fn field(&self, ty: &Ty, name: &str) -> Option<&Field> {
        let record = match ty {
            Ty::Nullable(inner) | Ty::List(inner) => return self.field(inner, name),
            Ty::Named(name) => self.records.get(name)?,
            _ => return None,
        };
        record
            .get(name)
            .or_else(|| record.get(&crate::codegen::snake_plain(name)))
    }
}

// A custom Serde representation may bear no relation to the Rust field.
fn custom(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("serde") || a.path().is_ident("cfg") || a.path().is_ident("cfg_attr")
    })
}
