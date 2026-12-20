// Copyright 2025 KONGSBERG
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice,
//    this list of conditions and the following disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice,
//    this list of conditions and the following disclaimer in the documentation
//    and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors
//    may be used to endorse or promote products derived from this software
//    without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
// ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
// WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
// FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
// DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
// CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
// OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
// OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::collections::HashSet;

use quote::{ToTokens, format_ident, quote};
use syn::ext::IdentExt;
use syn::meta::ParseNestedMeta;
use syn::punctuated::Punctuated;
use syn::{
    Data, DeriveInput, Expr, ExprLit, Fields, Ident, Index, Lit, LitInt, LitStr, Member, Token,
    Type, Variant,
};

use crate::utils::assign_member_ids;

const MAX_MEMBER_ID: u32 = 0x0FFF_FFFF;

fn member_id_range_error(tokens: impl ToTokens) -> syn::Error {
    syn::Error::new_spanned(tokens, "member id must not exceed `0x0FFFFFFF`")
}

fn parse_string(meta: &ParseNestedMeta) -> syn::Result<LitStr> {
    match meta.value()?.parse()? {
        Expr::Lit(ExprLit {
            lit: Lit::Str(lit), ..
        }) => Ok(lit),
        expr => Err(syn::Error::new_spanned(expr, "expected a string literal")),
    }
}

fn parse_integer(meta: &ParseNestedMeta) -> syn::Result<LitInt> {
    match meta.value()?.parse()? {
        Expr::Lit(ExprLit {
            lit: Lit::Int(lit), ..
        }) => Ok(lit),
        expr => Err(syn::Error::new_spanned(expr, "expected an integer literal")),
    }
}

fn check_repeated(meta: &ParseNestedMeta, seen_keys: &mut HashSet<String>) -> syn::Result<()> {
    if let Some(ident) = meta.path.get_ident()
        && !seen_keys.insert(ident.unraw().to_string())
    {
        return Err(meta.error("repeated `cts` attribute"));
    }

    Ok(())
}

#[derive(Debug, Clone)]
pub enum Extensibility {
    Final,
    Appendable,
    Mutable,
}

impl Extensibility {
    pub fn as_flag_expr(&self) -> proc_macro2::TokenStream {
        match self {
            Extensibility::Final => quote!(::intercom_cts::TypeFlag::IS_FINAL),
            Extensibility::Appendable => quote!(::intercom_cts::TypeFlag::IS_APPENDABLE),
            Extensibility::Mutable => quote!(::intercom_cts::TypeFlag::IS_MUTABLE),
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s {
            "final" => Some(Extensibility::Final),
            "appendable" => Some(Extensibility::Appendable),
            "mutable" => Some(Extensibility::Mutable),
            _ => None,
        }
    }
}

pub struct TypeAttrs {
    pub ident: Ident,
    pub data: TypeData,
    pub name: Option<String>,
    pub extensibility: Option<Extensibility>,
    pub final_: bool,
    pub appendable_: bool,
    pub mutable_: bool,
    pub nested: bool,
}

pub enum TypeData {
    Struct(Vec<FieldAttrs>),
    Enum(Vec<VariantAttrs>),
}

impl TypeAttrs {
    pub fn from_derive_input(input: &DeriveInput) -> syn::Result<Self> {
        if !input.generics.params.is_empty() {
            return Err(syn::Error::new_spanned(
                &input.generics,
                "generic types are not supported",
            ));
        }

        let mut name = None;
        let mut extensibility = None;
        let mut final_ = false;
        let mut appendable_ = false;
        let mut mutable_ = false;
        let mut nested = false;

        let mut seen_keys = HashSet::new();

        for attr in &input.attrs {
            if !attr.path().is_ident("cts") {
                continue;
            }

            attr.parse_nested_meta(|meta| {
                check_repeated(&meta, &mut seen_keys)?;

                if meta.path.is_ident("name") {
                    let lit = parse_string(&meta)?;
                    name = Some(lit.value());
                } else if meta.path.is_ident("extensibility") {
                    let lit = parse_string(&meta)?;
                    let Some(value) = Extensibility::from_str(&lit.value()) else {
                        return Err(syn::Error::new_spanned(
                            &lit,
                            "unknown extensibility, expected `final`, `appendable`, or `mutable`",
                        ));
                    };
                    extensibility = Some(value);
                } else if meta.path.is_ident("final") || meta.path.is_ident("r#final") {
                    final_ = true;
                } else if meta.path.is_ident("appendable") {
                    appendable_ = true;
                } else if meta.path.is_ident("mutable") {
                    mutable_ = true;
                } else if meta.path.is_ident("nested") {
                    nested = true;
                } else {
                    return Err(meta.error("unknown `cts` type attribute"));
                }
                Ok(())
            })?;
        }

        let data = match &input.data {
            Data::Struct(data_struct) => {
                let fields = match &data_struct.fields {
                    Fields::Named(fields) => FieldAttrs::from_fields(&fields.named)?,
                    Fields::Unnamed(fields) => FieldAttrs::from_fields(&fields.unnamed)?,
                    Fields::Unit => {
                        return Err(syn::Error::new_spanned(
                            input,
                            "unit structs are not supported",
                        ));
                    }
                };
                TypeData::Struct(fields)
            }
            Data::Enum(data_enum) => {
                if data_enum.variants.is_empty() {
                    return Err(syn::Error::new_spanned(
                        input,
                        "empty enums are not supported",
                    ));
                }

                let variants = data_enum
                    .variants
                    .iter()
                    .map(VariantAttrs::from_variant)
                    .collect::<syn::Result<_>>()?;
                TypeData::Enum(variants)
            }
            Data::Union(_) => {
                return Err(syn::Error::new_spanned(input, "unions are not supported"));
            }
        };

        Ok(TypeAttrs {
            ident: input.ident.clone(),
            data,
            name,
            extensibility,
            final_,
            appendable_,
            mutable_,
            nested,
        })
    }

    pub fn type_name(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.ident.to_string())
    }

    pub fn extensibility(&self) -> syn::Result<Extensibility> {
        if let Some(ext) = &self.extensibility {
            if self.final_ || self.appendable_ || self.mutable_ {
                return Err(syn::Error::new_spanned(
                    &self.ident,
                    "cannot specify both `extensibility = \"...\"` and shorthand flags like \
                     `r#final`",
                ));
            }
            return Ok(ext.clone());
        }

        let count = [self.final_, self.appendable_, self.mutable_]
            .iter()
            .filter(|&&x| x)
            .count();

        if count > 1 {
            return Err(syn::Error::new_spanned(
                &self.ident,
                "can only specify one of `r#final`, `appendable`, or `mutable`",
            ));
        }

        if self.final_ {
            Ok(Extensibility::Final)
        } else if self.mutable_ {
            Ok(Extensibility::Mutable)
        } else {
            Ok(Extensibility::Appendable)
        }
    }

    pub fn type_flags(&self) -> syn::Result<proc_macro2::TokenStream> {
        let ext = self.extensibility()?;
        let mut flag_expr = ext.as_flag_expr();

        if self.nested {
            flag_expr = quote!(#flag_expr.union(::intercom_cts::TypeFlag::IS_NESTED));
        }

        if self.is_keyed() {
            flag_expr = quote!(#flag_expr.union(::intercom_cts::TypeFlag::IS_KEYED));
        }

        Ok(flag_expr)
    }

    pub fn is_newtype(&self) -> bool {
        if let TypeData::Struct(fields) = &self.data {
            fields.len() == 1 && matches!(fields[0].member, Member::Unnamed(_))
        } else {
            false
        }
    }

    pub fn is_keyed(&self) -> bool {
        if let TypeData::Struct(fields) = &self.data {
            fields.iter().any(|f| f.key)
        } else {
            false
        }
    }
}

#[derive(Clone)]
pub struct FieldAttrs {
    pub member: Member,
    pub ty: Type,
    pub name: Option<String>,
    pub id: Option<u32>,
    pub key: bool,
    pub must_understand: bool,
    pub non_serialized: bool,
}

impl FieldAttrs {
    fn from_fields(fields: &Punctuated<syn::Field, Token![,]>) -> syn::Result<Vec<Self>> {
        let attrs = fields
            .iter()
            .enumerate()
            .map(|(index, field)| Self::from_field(index, field))
            .collect::<syn::Result<Vec<_>>>()?;

        let serialized_fields = fields
            .iter()
            .zip(&attrs)
            .filter(|(_, attrs)| !attrs.non_serialized);
        let member_ids = assign_member_ids(attrs.iter().filter(|attrs| !attrs.non_serialized));
        let mut seen_ids = HashSet::new();

        for ((field, _), member_id) in serialized_fields.zip(member_ids) {
            if member_id > MAX_MEMBER_ID {
                return Err(member_id_range_error(field));
            }

            if !seen_ids.insert(member_id) {
                return Err(syn::Error::new_spanned(
                    field,
                    format!("duplicate member id `{member_id}`"),
                ));
            }
        }

        Ok(attrs)
    }

    fn from_field(index: usize, field: &syn::Field) -> syn::Result<Self> {
        let mut name = None;
        let mut id = None;
        let mut key = false;
        let mut must_understand = false;
        let mut non_serialized = false;

        let mut seen_keys = HashSet::new();

        for attr in &field.attrs {
            if !attr.path().is_ident("cts") {
                continue;
            }

            attr.parse_nested_meta(|meta| {
                check_repeated(&meta, &mut seen_keys)?;

                if meta.path.is_ident("name") {
                    let lit = parse_string(&meta)?;
                    name = Some(lit.value());
                } else if meta.path.is_ident("id") {
                    let lit = parse_integer(&meta)?;
                    let member_id = lit
                        .base10_parse::<u32>()
                        .ok()
                        .filter(|member_id| *member_id <= MAX_MEMBER_ID);

                    let Some(member_id) = member_id else {
                        return Err(member_id_range_error(&lit));
                    };
                    id = Some(member_id);
                } else if meta.path.is_ident("key") {
                    key = true;
                } else if meta.path.is_ident("must_understand") {
                    must_understand = true;
                } else if meta.path.is_ident("non_serialized") {
                    non_serialized = true;
                } else {
                    return Err(meta.error("unknown `cts` field attribute"));
                }
                Ok(())
            })?;
        }

        let member = match &field.ident {
            Some(ident) => Member::Named(ident.clone()),
            None => Member::Unnamed(Index::from(index)),
        };

        Ok(FieldAttrs {
            member,
            ty: field.ty.clone(),
            name,
            id,
            key,
            must_understand,
            non_serialized,
        })
    }

    pub fn field_ident(&self) -> Ident {
        match &self.member {
            Member::Named(ident) => ident.clone(),
            Member::Unnamed(index) => format_ident!("field{}", index.index),
        }
    }

    pub fn field_name(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| self.field_ident().to_string())
    }

    pub fn with_named_member(&self) -> Self {
        Self {
            member: Member::Named(self.field_ident()),
            ..self.clone()
        }
    }

    pub fn is_option_type(&self) -> bool {
        if let Type::Path(type_path) = &self.ty
            && let Some(segment) = type_path.path.segments.last()
        {
            return segment.ident == "Option";
        }
        false
    }

    pub fn is_optional(&self) -> bool {
        self.is_option_type()
    }

    pub fn member_flags(&self) -> proc_macro2::TokenStream {
        let mut flag_expr = quote!(::intercom_cts::MemberFlag::nil());

        if self.key {
            flag_expr = quote!(#flag_expr.union(::intercom_cts::MemberFlag::IS_KEY));
        }

        if self.must_understand {
            flag_expr = quote!(#flag_expr.union(::intercom_cts::MemberFlag::IS_MUST_UNDERSTAND));
        }

        if self.is_optional() {
            flag_expr = quote!(#flag_expr.union(::intercom_cts::MemberFlag::IS_OPTIONAL));
        }

        flag_expr
    }
}

pub enum VariantData {
    Unit,
    Newtype(Box<FieldAttrs>),
    Struct(Vec<FieldAttrs>),
}

pub struct VariantAttrs {
    pub ident: Ident,
    pub data: VariantData,
    pub name: Option<String>,
    pub disc: Option<syn::Expr>,
}

impl VariantAttrs {
    fn from_variant(variant: &Variant) -> syn::Result<Self> {
        let mut name = None;
        let mut disc = None;

        let mut seen_keys = HashSet::new();

        for attr in &variant.attrs {
            if !attr.path().is_ident("cts") {
                continue;
            }

            attr.parse_nested_meta(|meta| {
                check_repeated(&meta, &mut seen_keys)?;

                if meta.path.is_ident("name") {
                    let lit = parse_string(&meta)?;
                    name = Some(lit.value());
                } else if meta.path.is_ident("disc") {
                    let value = meta.value()?;
                    disc = Some(value.parse()?);
                } else {
                    return Err(meta.error("unknown `cts` variant attribute"));
                }
                Ok(())
            })?;
        }

        let data = match &variant.fields {
            Fields::Named(fields) => VariantData::Struct(FieldAttrs::from_fields(&fields.named)?),
            Fields::Unnamed(fields) => {
                let mut fields = FieldAttrs::from_fields(&fields.unnamed)?;

                if fields.len() == 1 {
                    VariantData::Newtype(Box::new(fields.remove(0)))
                } else {
                    VariantData::Struct(fields)
                }
            }
            Fields::Unit => VariantData::Unit,
        };

        Ok(VariantAttrs {
            ident: variant.ident.clone(),
            data,
            name,
            disc,
        })
    }

    pub fn variant_name(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.ident.to_string())
    }

    pub fn is_unit(&self) -> bool {
        matches!(self.data, VariantData::Unit)
    }
}
