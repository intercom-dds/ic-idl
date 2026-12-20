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

use quote::{format_ident, quote};
use syn::{Ident, Type};

use crate::attrs::{FieldAttrs, TypeAttrs, VariantAttrs};

pub enum TypeKind {
    Enum,
    Union,
}

pub fn determine_type_kind(variants: &[VariantAttrs]) -> TypeKind {
    if variants.iter().all(VariantAttrs::is_unit) {
        TypeKind::Enum
    } else {
        TypeKind::Union
    }
}

pub fn variant_struct_ident(attrs: &TypeAttrs, variant: &VariantAttrs) -> Ident {
    format_ident!("__{}_{}_Owned", attrs.ident, variant.ident)
}

pub fn variant_struct_ref_ident(attrs: &TypeAttrs, variant: &VariantAttrs) -> Ident {
    format_ident!("__{}_{}_Ref", attrs.ident, variant.ident)
}

pub fn default_value(ty: &Type) -> proc_macro2::TokenStream {
    if let Type::Array(array) = ty {
        let elem = default_value(&array.elem);
        quote!(::std::array::from_fn(|_| #elem))
    } else {
        quote!(<#ty>::default())
    }
}

pub fn assign_member_info_indices(variants: &[VariantAttrs]) -> Vec<Option<usize>> {
    let mut next_idx = 0usize;

    variants
        .iter()
        .map(|variant| {
            if variant.is_unit() {
                None
            } else {
                let idx = next_idx;
                next_idx += 1;
                Some(idx)
            }
        })
        .collect()
}

pub fn assign_member_ids<'a>(fields: impl IntoIterator<Item = &'a FieldAttrs>) -> Vec<u32> {
    let mut next_id = 0u32;
    fields
        .into_iter()
        .map(|field| {
            if let Some(id) = field.id {
                next_id = id + 1;
                id
            } else {
                let id = next_id;
                next_id += 1;
                id
            }
        })
        .collect()
}

pub fn expand_discriminant_consts(
    discriminants: &[proc_macro2::TokenStream],
) -> (Vec<Ident>, proc_macro2::TokenStream) {
    let idents: Vec<_> = (0..discriminants.len())
        .map(|idx| format_ident!("__DISC_{}", idx))
        .collect();

    let consts = quote! {
        #(const #idents: i32 = #discriminants;)*
    };

    (idents, consts)
}

pub fn assign_variant_discriminants(variants: &[VariantAttrs]) -> Vec<proc_macro2::TokenStream> {
    let mut next_disc = 0i32;
    let mut base: Option<&syn::Expr> = None;
    let mut offset = 0i32;

    variants
        .iter()
        .map(|variant| {
            if let Some(disc) = &variant.disc {
                base = Some(disc);
                offset = 1;
                quote!(#disc)
            } else if let Some(base) = base {
                let step = proc_macro2::Literal::i32_unsuffixed(offset);
                offset += 1;
                quote!((#base) + #step)
            } else {
                let disc = next_disc;
                next_disc += 1;
                quote!(#disc)
            }
        })
        .collect()
}
