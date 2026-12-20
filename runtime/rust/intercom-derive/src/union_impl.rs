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

use crate::attrs::{FieldAttrs, TypeAttrs, TypeData, VariantAttrs, VariantData};
use crate::utils::{
    assign_member_info_indices, assign_variant_discriminants, default_value,
    expand_discriminant_consts, variant_struct_ident, variant_struct_ref_ident,
};
use crate::{struct_impl, type_descriptor};

pub fn expand_variant_structs(
    attrs: &TypeAttrs,
    variants: &[VariantAttrs],
) -> syn::Result<proc_macro2::TokenStream> {
    let mut variant_structs = vec![];

    for variant in variants {
        let VariantData::Struct(fields) = &variant.data else {
            continue;
        };

        let struct_ident = variant_struct_ident(attrs, variant);
        let ref_ident = variant_struct_ref_ident(attrs, variant);
        let fields: Vec<_> = fields.iter().map(FieldAttrs::with_named_member).collect();

        let struct_attrs = TypeAttrs {
            ident: struct_ident.clone(),
            data: TypeData::Struct(fields.clone()),
            name: Some(format!("{}_{}", attrs.type_name(), variant.ident)),
            extensibility: attrs.extensibility.clone(),
            final_: attrs.final_,
            appendable_: attrs.appendable_,
            mutable_: attrs.mutable_,
            nested: attrs.nested,
        };

        let field_idents: Vec<_> = fields.iter().map(FieldAttrs::field_ident).collect();
        let field_tys: Vec<_> = fields.iter().map(|f| &f.ty).collect();

        let ref_fields: Vec<_> = fields.iter().filter(|f| !f.non_serialized).collect();
        let ref_field_idents: Vec<_> = ref_fields.iter().map(|f| f.field_ident()).collect();
        let ref_field_tys: Vec<_> = ref_fields.iter().map(|f| &f.ty).collect();

        let (ref_generics, ref_ty) = if ref_fields.is_empty() {
            (quote!(), quote!(#ref_ident))
        } else {
            (quote!(<'a>), quote!(#ref_ident<'_>))
        };

        let type_info = type_descriptor::expand_struct_contents(&struct_attrs, &fields)?;
        let marshal = struct_impl::expand_marshal_ref(&ref_ty, &fields);
        let unmarshal = struct_impl::expand_unmarshal(&struct_attrs, &fields);

        variant_structs.push(quote! {
            #[allow(non_camel_case_types)]
            struct #struct_ident {
                #(#field_idents: #field_tys,)*
            }

            #[allow(non_camel_case_types)]
            struct #ref_ident #ref_generics {
                #(#ref_field_idents: &'a #ref_field_tys,)*
            }

            const _: () = {
                #type_info
                #marshal
                #unmarshal
            };
        });
    }

    Ok(quote! {
        #(#variant_structs)*
    })
}

pub fn expand_disc_method(
    attrs: &TypeAttrs,
    variants: &[VariantAttrs],
) -> proc_macro2::TokenStream {
    let ident = &attrs.ident;
    let discriminants = assign_variant_discriminants(variants);

    let match_arms: Vec<_> = variants
        .iter()
        .zip(&discriminants)
        .map(|(variant, disc)| {
            let variant_ident = &variant.ident;

            quote! {
                Self::#variant_ident { .. } => #disc,
            }
        })
        .collect();

    quote! {
        impl #ident {
            pub const fn disc(&self) -> i32 {
                match self {
                    #(#match_arms)*
                }
            }
        }
    }
}

pub fn expand_marshal(attrs: &TypeAttrs, variants: &[VariantAttrs]) -> proc_macro2::TokenStream {
    let ident = &attrs.ident;
    let info_indices = assign_member_info_indices(variants);

    let match_arms: Vec<_> = variants
        .iter()
        .zip(&info_indices)
        .map(|(variant, idx)| {
            let variant_ident = &variant.ident;

            match &variant.data {
                VariantData::Unit => quote! {
                    Self::#variant_ident => state.encode_null(),
                },
                VariantData::Newtype(_) => quote! {
                    Self::#variant_ident(v) => state.encode_variant(&MEMBER_INFO[#idx], v),
                },
                VariantData::Struct(fields) => {
                    let ref_ident = variant_struct_ref_ident(attrs, variant);

                    let ref_fields: Vec<_> = fields.iter().filter(|f| !f.non_serialized).collect();
                    let members: Vec<_> = ref_fields.iter().map(|f| &f.member).collect();
                    let field_idents: Vec<_> = ref_fields.iter().map(|f| f.field_ident()).collect();
                    let bindings: Vec<_> = field_idents
                        .iter()
                        .map(|field_ident| format_ident!("__{}", field_ident))
                        .collect();

                    let rest = if ref_fields.len() == fields.len() {
                        quote!()
                    } else {
                        quote!(..)
                    };

                    quote! {
                        Self::#variant_ident { #(#members: #bindings,)* #rest } => {
                            state.encode_variant(
                                &MEMBER_INFO[#idx],
                                &#ref_ident { #(#field_idents: #bindings,)* },
                            )
                        }
                    }
                }
            }
        })
        .collect();

    quote! {
        impl ::intercom_cts::Marshal for #ident {
            fn marshal<'a, S>(&self, ar: S) -> ::std::result::Result<S::Ok, S::Error>
            where
                S: ::intercom_cts::encode::Serializer<'a>,
            {
                use ::intercom_cts::encode::UnionSerializer as _;

                let mut state = ar.encode_union(&TYPE_INFO)?;
                state.encode_discriminant(&self.disc())?;
                match self {
                    #(#match_arms)*
                }
            }
        }
    }
}

pub fn expand_unmarshal(attrs: &TypeAttrs, variants: &[VariantAttrs]) -> proc_macro2::TokenStream {
    let ident = &attrs.ident;
    let discriminants = assign_variant_discriminants(variants);
    let info_indices = assign_member_info_indices(variants);

    let decode_variants: Vec<_> = variants
        .iter()
        .zip(&info_indices)
        .map(|(variant, idx)| {
            let variant_ident = &variant.ident;

            match &variant.data {
                VariantData::Unit => quote! {
                    {
                        state.decode_null()?;
                        Self::#variant_ident
                    }
                },
                VariantData::Newtype(field) => {
                    let field_ty = &field.ty;
                    let field_default = default_value(field_ty);

                    quote! {
                        {
                            let mut value: #field_ty = #field_default;
                            state.decode_variant(&MEMBER_INFO[#idx], &mut value)?;
                            Self::#variant_ident(value)
                        }
                    }
                }
                VariantData::Struct(fields) => {
                    let struct_ident = variant_struct_ident(attrs, variant);
                    let members: Vec<_> = fields.iter().map(|f| &f.member).collect();
                    let field_idents: Vec<_> = fields.iter().map(FieldAttrs::field_ident).collect();
                    let field_defaults: Vec<_> =
                        fields.iter().map(|f| default_value(&f.ty)).collect();

                    quote! {
                        {
                            let mut value = #struct_ident {
                                #(#field_idents: #field_defaults,)*
                            };
                            state.decode_variant(&MEMBER_INFO[#idx], &mut value)?;
                            Self::#variant_ident {
                                #(#members: value.#field_idents,)*
                            }
                        }
                    }
                }
            }
        })
        .collect();

    let decode_first_variant = &decode_variants[0];
    let (disc_idents, disc_consts) = expand_discriminant_consts(&discriminants);

    quote! {
        impl ::intercom_cts::Unmarshal for #ident {
            fn unmarshal_mut<'a, D>(&mut self, ar: D) -> ::std::result::Result<(), D::Error>
            where
                D: ::intercom_cts::decode::Deserializer<'a>,
            {
                use ::intercom_cts::decode::UnionDeserializer as _;

                #disc_consts

                let mut state = ar.decode_union(&TYPE_INFO)?;
                let mut disc = i32::default();
                state.decode_discriminant(&mut disc)?;
                *self = match disc {
                    #(#disc_idents => #decode_variants,)*
                    _ => #decode_first_variant
                };
                Ok(())
            }
        }
    }
}
