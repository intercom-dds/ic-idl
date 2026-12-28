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

use ic_diagnostic::{Label, error_span};
use ic_hir::ResolvedGraph;
use ic_hir::hir::{Ann, AnnParam, Def, DefKind, Member, Ty, TyKind, UnionTy, Variant};
use ic_hir::visit::Visitor;
use ic_hir_analysis::annotation::builtin_annotation;

use crate::{Category, Lint, LintCtx};

pub struct DuplicateBounds<'a> {
    ctx: &'a LintCtx<'a>,
    hir: &'a ResolvedGraph,
}

impl<'a> Lint<'a> for DuplicateBounds<'a> {
    fn name() -> &'static str {
        "duplicate-bounds"
    }

    fn category() -> Category {
        Category::Semantic
    }

    fn description() -> &'static str {
        "detects duplicate @min, @max, @range, @default, or @unit annotations across typedef chains"
    }

    fn check_hir(ctx: &'a LintCtx<'_>, hir: &ResolvedGraph) {
        let mut visitor = DuplicateBounds { ctx, hir };
        ic_hir::visit::walk_tree(&mut visitor, hir);
    }
}

#[derive(Default)]
struct InheritedAnnotations<'a> {
    min: Option<&'a Ann>,
    max: Option<&'a Ann>,
    range: Option<&'a Ann>,
    default: Option<&'a Ann>,
    unit: Option<&'a Ann>,
}

impl<'a> InheritedAnnotations<'a> {
    fn has_any(&self) -> bool {
        self.min.is_some()
            || self.max.is_some()
            || self.range.is_some()
            || self.default.is_some()
            || self.unit.is_some()
    }

    fn collect(ctx: &ic_hir::Context, annotations: &'a [Ann]) -> Self {
        Self {
            min: builtin_annotation(ctx, annotations, "min"),
            max: builtin_annotation(ctx, annotations, "max"),
            range: builtin_annotation(ctx, annotations, "range"),
            ..Self::collect_default_and_unit(ctx, annotations)
        }
    }

    fn collect_default_and_unit(ctx: &ic_hir::Context, annotations: &'a [Ann]) -> Self {
        Self {
            default: builtin_annotation(ctx, annotations, "default"),
            unit: builtin_annotation(ctx, annotations, "unit"),
            ..Self::default()
        }
    }
}

impl DuplicateBounds<'_> {
    fn check_annotations(&self, annotations: &[Ann], ty: &Ty, location: &str) {
        let mut local = InheritedAnnotations::collect(&self.hir.context, annotations);

        if local.range.is_some() && (local.min.is_some() || local.max.is_some()) {
            self.report_range_with_min_max(&local);
            (local.min, local.max, local.range) = (None, None, None);
        }

        self.check_inherited_annotations(&local, ty, location);
    }

    fn check_inherited_annotations(
        &self,
        local: &InheritedAnnotations<'_>,
        ty: &Ty,
        location: &str,
    ) {
        if let TyKind::Adt(def_id) = ty.kind
            && local.has_any()
        {
            self.check_typedef_chain(def_id, local, location);
        }
    }

    fn check_typedef_chain(
        &self,
        mut def_id: ic_hir::hir::DefId,
        local: &InheritedAnnotations<'_>,
        location: &str,
    ) {
        loop {
            let def = self.hir.context.type_of(def_id);

            let DefKind::Alias(alias) = &def.kind else {
                break;
            };

            let inherited = InheritedAnnotations::collect(&self.hir.context, &def.annotations);

            for (name, local_ann, typedef_ann) in [
                ("@default", local.default, inherited.default),
                ("@unit", local.unit, inherited.unit),
            ] {
                if let (Some(local_ann), Some(typedef_ann)) = (local_ann, typedef_ann) {
                    self.report_duplicate(name, local_ann, typedef_ann, &def.ident.name, location);
                }
            }

            if let Some(local_ann) = local.min {
                if let Some(typedef_ann) = inherited.min {
                    self.report_duplicate(
                        "@min",
                        local_ann,
                        typedef_ann,
                        &def.ident.name,
                        location,
                    );
                }
                if let Some(typedef_ann) = inherited.range {
                    self.report_conflict_with_range(
                        "@min",
                        local_ann,
                        typedef_ann,
                        &def.ident.name,
                        location,
                    );
                }
            }

            if let Some(local_ann) = local.max {
                if let Some(typedef_ann) = inherited.max {
                    self.report_duplicate(
                        "@max",
                        local_ann,
                        typedef_ann,
                        &def.ident.name,
                        location,
                    );
                }
                if let Some(typedef_ann) = inherited.range {
                    self.report_conflict_with_range(
                        "@max",
                        local_ann,
                        typedef_ann,
                        &def.ident.name,
                        location,
                    );
                }
            }

            if let Some(local_ann) = local.range {
                if let Some(typedef_ann) = inherited.range {
                    self.report_duplicate(
                        "@range",
                        local_ann,
                        typedef_ann,
                        &def.ident.name,
                        location,
                    );
                }
                if let Some(typedef_ann) = inherited.min {
                    self.report_conflict_with_range(
                        "@range",
                        local_ann,
                        typedef_ann,
                        &def.ident.name,
                        location,
                    );
                }
                if let Some(typedef_ann) = inherited.max {
                    self.report_conflict_with_range(
                        "@range",
                        local_ann,
                        typedef_ann,
                        &def.ident.name,
                        location,
                    );
                }
            }

            match alias.ty.kind {
                TyKind::Adt(next_id) => def_id = next_id,
                _ => break,
            }
        }
    }

    fn report_range_with_min_max(&self, bounds: &InheritedAnnotations<'_>) {
        let range_ann = bounds.range.unwrap();
        let other_ann = bounds.min.or(bounds.max).unwrap();
        let other_name = if bounds.min.is_some() { "@min" } else { "@max" };

        Self::report(
            self.ctx,
            error_span(
                format!("@range cannot be used together with {other_name}"),
                Label::new(range_ann.ident.span).message("@range annotation here"),
            )
            .label(
                Label::new(other_ann.ident.span).message(format!("{other_name} annotation here")),
            )
            .help("use either @range or @min/@max, not both"),
        );
    }

    fn report_duplicate(
        &self,
        name: &str,
        local: &Ann,
        typedef: &Ann,
        typedef_name: &str,
        location: &str,
    ) {
        let help = if location == "typedef" {
            format!("remove {name} from one of the typedefs")
        } else {
            format!("remove {name} from either the {location} or the typedef")
        };

        Self::report(
            self.ctx,
            error_span(
                format!("{name} is already defined on typedef `{typedef_name}`"),
                Label::new(local.ident.span).message(format!("{name} on {location}")),
            )
            .label(
                Label::new(typedef.ident.span)
                    .message(format!("{name} already defined on `{typedef_name}`")),
            )
            .help(help),
        );
    }

    fn report_conflict_with_range(
        &self,
        local_name: &str,
        local: &Ann,
        typedef: &Ann,
        typedef_name: &str,
        location: &str,
    ) {
        let (first, second) = if local_name == "@range" {
            ("@range", "@min or @max")
        } else {
            (local_name, "@range")
        };

        Self::report(
            self.ctx,
            error_span(
                format!("{first} conflicts with {second} on typedef `{typedef_name}`"),
                Label::new(local.ident.span).message(format!("{first} on {location}")),
            )
            .label(
                Label::new(typedef.ident.span)
                    .message(format!("conflicting annotation on `{typedef_name}`")),
            )
            .help("use either @range or @min/@max, not both"),
        );
    }
}

impl<'a> Visitor<'a> for DuplicateBounds<'a> {
    fn context(&self) -> &'a ic_hir::Context {
        &self.hir.context
    }

    fn visit_member(&mut self, member: &'a Member) {
        self.check_annotations(&member.annotations, &member.ty, "member");
    }

    fn visit_union(&mut self, _def: &'a Def, data: &'a UnionTy) {
        let local = InheritedAnnotations {
            default: builtin_annotation(&self.hir.context, &data.disc.annotations, "default"),
            ..InheritedAnnotations::default()
        };
        self.check_inherited_annotations(&local, &data.disc.ty, "discriminator");
        ic_hir::visit::walk_union(self, data);
    }

    fn visit_variant(&mut self, variant: &'a Variant) {
        self.check_annotations(&variant.annotations, &variant.ty, "variant");
    }

    fn visit_ann_param(&mut self, param: &'a AnnParam) {
        let local =
            InheritedAnnotations::collect_default_and_unit(&self.hir.context, &param.annotations);
        self.check_inherited_annotations(&local, &param.ty, "annotation member");
    }

    fn visit_def(&mut self, def: &'a Def) {
        if let DefKind::Alias(alias) = &def.kind {
            self.check_annotations(&def.annotations, &alias.ty, "typedef");
        }
        ic_hir::visit::walk_def(self, def);
    }
}
