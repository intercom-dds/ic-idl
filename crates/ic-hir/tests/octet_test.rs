// Copyright 2024 KONGSBERG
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

use ic_hir::hir::{DefKind, PrimitiveTy, TyKind};

mod common;

#[test]
fn octet_distinct_from_uint8() {
    let idl = r"
        struct S {
            octet a;
            uint8 b;
            int8 c;
        };
    ";

    let hir = common::parse_and_resolve_successfully(idl);

    let members = hir
        .context
        .definitions
        .iter()
        .find_map(|(_, def)| match &def.kind {
            DefKind::Struct(struct_ty) => Some(&struct_ty.members),
            _ => None,
        })
        .expect("struct not found");

    let tys: Vec<_> = members.iter().map(|member| &member.ty.kind).collect();
    assert!(matches!(tys[0], TyKind::Primitive(PrimitiveTy::Octet)));
    assert!(matches!(tys[1], TyKind::Primitive(PrimitiveTy::UInt8)));
    assert!(matches!(tys[2], TyKind::Primitive(PrimitiveTy::Int8)));
}
