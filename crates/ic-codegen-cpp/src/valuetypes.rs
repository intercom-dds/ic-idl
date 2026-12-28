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

use ic_emit::printer::{Twine, w};
use ic_hir::hir::{Def, DefKind, ValueTy};
use ic_hir_analysis::annotation::{MemberLike, is_external};

use crate::codegen::CppGen;

impl CppGen<'_> {
    pub fn emit_valuetype(
        &self,
        decl_w: &mut Twine,
        impl_w: &mut Twine,
        def: &Def,
        valuetype_ty: &ValueTy,
    ) {
        let valuetype_name = &def.ident.name;
        let all_members = self.collect_all_members(def.id);
        let external_member = all_members
            .iter()
            .any(|m| is_external(&self.hir.context, m));

        w!(decl_w, "class ", valuetype_name);
        if let Some(parent) = valuetype_ty.parent {
            w!(decl_w, " : public ", self.scoped_name(parent.def_id, def.id));
        }

        w!(decl_w, " {\n");
        w!(decl_w, "public:\n");

        for &nested_id in &valuetype_ty.definitions {
            self.emit_definition(decl_w, impl_w, nested_id);
        }

        self.emit_valuetype_constructors(decl_w, def, external_member);
        w!(decl_w, "virtual ~", valuetype_name, "() = default;\n");
        Self::emit_valuetype_comparison_operators(decl_w, valuetype_name);

        for proto in &valuetype_ty.prototypes {
            self.emit_prototype_declaration(decl_w, def, proto);
        }

        if !valuetype_ty.prototypes.is_empty() {
            w!(decl_w, "\n");
        }

        let members = self.collect_members(def.id);
        for member in &members {
            self.emit_member(decl_w, member, def.id);
        }

        w!(decl_w, "};\n\n");

        self.emit_typedef_sequence(decl_w, def);
        self.emit_type_traits(impl_w, def);
        self.emit_hash_declaration(impl_w, def);
        self.emit_serializer_specialization(impl_w, def);
        self.emit_formatter_specialization(impl_w, def);
        self.emit_stream_operator(decl_w, def);

        if !all_members.is_empty() {
            self.emit_valuetype_constructor_impl(impl_w, def, valuetype_ty);
        }
        if external_member {
            self.emit_struct_like_copy_constructor_and_operator_impl(impl_w, def, &all_members);
        }
        self.emit_struct_like_comparison_impl(impl_w, def, &all_members);

        for proto in &valuetype_ty.prototypes {
            self.emit_prototype_stub_implementation(impl_w, def, proto);
        }
    }

    fn emit_valuetype_constructors(&self, w: &mut Twine, def: &Def, external_member: bool) {
        let valuetype_name = &def.ident.name;

        w!(w, valuetype_name, "()");
        if matches!(&def.kind, DefKind::Valuetype(v) if v.members.is_empty() && v.attributes.is_empty())
        {
            w!(w, " = default");
        }
        w!(w, ";\n");
        if external_member {
            w!(w, valuetype_name, "(const ", valuetype_name, "&);\n");
            w!(w, valuetype_name, "& operator=(const ", valuetype_name, "&);\n");
        } else {
            w!(w, valuetype_name, "(const ", valuetype_name, "&) = default;\n");
            w!(w, valuetype_name, "& operator=(const ", valuetype_name, "&) = default;\n");
        }
        w!(w, valuetype_name, "(", valuetype_name, " &&) = default;\n");
        w!(w, valuetype_name, "& operator=(", valuetype_name, " &&) = default;\n");

        let all_members = self.collect_all_members(def.id);

        if !all_members.is_empty() {
            if all_members.len() == 1 {
                w!(w, "explicit ");
            }
            w!(w, valuetype_name, "(\n");
            for (i, member) in all_members.iter().enumerate() {
                let ty_str = self.member_cpp_type(member.ty(), member, def.id);
                w!(w, ty_str, " a_", member.name());
                if i < all_members.len() - 1 {
                    w!(w, ",\n");
                }
            }
            w!(w, ");\n");
        }
    }

    fn emit_valuetype_comparison_operators(w: &mut Twine, valuetype_name: &str) {
        w!(w, "bool operator<(const ", valuetype_name, " & a_other) const;\n");
        w!(w, "bool operator==(const ", valuetype_name, " & a_other) const;\n");
        w!(w, "bool operator!=(const ", valuetype_name, " & a_other) const { return !(*this == a_other); }\n");
        w!(w, "bool operator>(const ", valuetype_name, " & a_other) const { return a_other < *this; }\n");
        w!(w, "bool operator<=(const ", valuetype_name, " & a_other) const { return !(a_other < *this); }\n");
        w!(w, "bool operator>=(const ", valuetype_name, " & a_other) const { return !(*this < a_other); }\n\n");
    }

    fn emit_prototype_declaration(&self, w: &mut Twine, def: &Def, proto: &ic_hir::hir::ProtoTy) {
        let return_type = self.cpp_type(&proto.ty, def.id);
        w!(w, return_type, " ", proto.ident.name, "(\n");

        for (i, param) in proto.params.iter().enumerate() {
            let param_type = self.cpp_type(&param.ty, def.id);
            w!(w, param_type, " a_", param.ident.name);
            if i < proto.params.len() - 1 {
                w!(w, ",\n");
            }
        }

        w!(w, "\n);\n");
    }

    fn emit_prototype_stub_implementation(
        &self,
        w: &mut Twine,
        def: &Def,
        proto: &ic_hir::hir::ProtoTy,
    ) {
        let qualified_name = self.scoped_name(def.id, None);
        let return_type = self.cpp_type(&proto.ty, def.id);

        w!(w, "inline ", return_type, " ", qualified_name, "::", proto.ident.name, "(\n");

        for (i, param) in proto.params.iter().enumerate() {
            let param_type = self.cpp_type(&param.ty, def.id);
            w!(w, param_type, " a_", param.ident.name);
            if i < proto.params.len() - 1 {
                w!(w, ",\n");
            }
        }

        w!(w, "\n) {\n");

        if !matches!(
            &proto.ty.kind,
            ic_hir::hir::TyKind::Primitive(ic_hir::hir::PrimitiveTy::Void)
        ) {
            w!(w, "\treturn ", return_type, "{};\n");
        }

        w!(w, "}\n\n");
    }

    fn emit_valuetype_constructor_impl(&self, w: &mut Twine, def: &Def, valuetype_ty: &ValueTy) {
        let qualified_name = self.scoped_name(def.id, None);
        let valuetype_name = &def.ident.name;
        let all_members = self.collect_all_members(def.id);

        let members = self.collect_members(def.id);
        if !members.is_empty() {
            w!(w, "inline ", qualified_name, "::", valuetype_name, "() :\n");
            w.indent();
            for (i, member) in members.iter().enumerate() {
                w!(w, member.name());
                self.emit_member_default(w, member, def.id);
                if i < members.len() - 1 {
                    w!(w, ",\n");
                }
            }
            w.dedent();
            w!(w, "\n{}\n\n");
        }

        w!(w, "inline ", qualified_name, "::", valuetype_name, "(\n");
        for (i, member) in all_members.iter().enumerate() {
            let ty_str = self.member_cpp_type(member.ty(), member, def.id);
            w!(w, ty_str, " a_", member.name());
            if i < all_members.len() - 1 {
                w!(w, ",\n");
            }
        }
        w!(w, "\n) : ");

        let mut has_parent = false;
        if let Some(parent) = valuetype_ty.parent {
            has_parent = true;
            let parent_name = self.scoped_name(parent.def_id, None);
            let parent_all_members = self.collect_all_members(parent.def_id);

            w!(w, parent_name, "(");
            for (i, member) in parent_all_members.iter().enumerate() {
                if self.should_use_move(member.ty(), Some(member)) {
                    w!(w, "std::move(a_", member.name(), ")");
                } else {
                    w!(w, "a_", member.name());
                }
                if i < parent_all_members.len() - 1 {
                    w!(w, ", ");
                }
            }
            w!(w, ")");
        }

        for (i, member) in self.collect_members(def.id).iter().enumerate() {
            if has_parent || i > 0 {
                w!(w, ",\n\t");
            }
            if self.should_use_move(member.ty(), Some(member)) {
                w!(w, member.name(), "(std::move(a_", member.name(), "))");
            } else {
                w!(w, member.name(), "(a_", member.name(), ")");
            }
        }

        w!(w, " {}\n\n");
    }
}
