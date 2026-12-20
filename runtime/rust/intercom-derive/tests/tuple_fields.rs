// Copyright 2026 KONGSBERG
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

use intercom_cts::{Marshal, TypeDescriptor, TypeKind, cdr2, json};

#[derive(Debug, Default, PartialEq, Marshal)]
struct Point(f64, f64);

#[derive(Debug, Default, PartialEq, Marshal)]
struct NamedPoint {
    field0: f64,
    field1: f64,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(mutable)]
struct Record(
    #[cts(id = 5)] u32,
    #[cts(name = "label")] String,
    Option<String>,
    #[cts(non_serialized)] u32,
);

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(mutable)]
struct NamedRecord {
    #[cts(id = 5)]
    field0: u32,
    #[cts(name = "label")]
    field1: String,
    field2: Option<String>,
    #[cts(non_serialized)]
    field3: u32,
}

#[derive(Debug, Default, PartialEq, Marshal)]
struct Meters(f64);

#[derive(Debug, Default, PartialEq, Marshal)]
struct Nothing();

#[derive(Debug, Default, PartialEq, Marshal)]
enum Shape {
    #[default]
    Missing,
    Pair(u32, String),
    Single(u8),
    Hollow(),
}

#[derive(Debug, Default, PartialEq, Marshal)]
enum NamedShape {
    #[default]
    Missing,
    Pair {
        field0: u32,
        field1: String,
    },
    Single(u8),
    Hollow {},
}

fn shapes() -> [Shape; 4] {
    [
        Shape::Missing,
        Shape::Pair(7, "seven".to_string()),
        Shape::Single(8),
        Shape::Hollow(),
    ]
}

fn named_shapes() -> [NamedShape; 4] {
    [
        NamedShape::Missing,
        NamedShape::Pair {
            field0: 7,
            field1: "seven".to_string(),
        },
        NamedShape::Single(8),
        NamedShape::Hollow {},
    ]
}

#[test]
fn tuple_struct_named_parity() {
    let point = Point(1.5, -2.5);
    let named_point = NamedPoint {
        field0: 1.5,
        field1: -2.5,
    };

    let bytes = cdr2::to_le_bytes(&point).unwrap();
    let named_bytes = cdr2::to_le_bytes(&named_point).unwrap();
    let decoded: Point = cdr2::from_le_bytes(&bytes).unwrap();
    assert_eq!(bytes, named_bytes);
    assert_eq!(decoded, point);

    let text = json::to_string(&point, false).unwrap();
    let named_text = json::to_string(&named_point, false).unwrap();
    let decoded: Point = json::from_str(&text).unwrap();
    assert_eq!(text, named_text);
    assert_eq!(decoded, point);
}

#[test]
fn tuple_struct_field_attrs() {
    for note in [None, Some("note".to_string())] {
        let record = Record(9, "title".to_string(), note.clone(), 0);
        let named_record = NamedRecord {
            field0: 9,
            field1: "title".to_string(),
            field2: note,
            field3: 0,
        };

        let bytes = cdr2::to_le_bytes(&record).unwrap();
        let named_bytes = cdr2::to_le_bytes(&named_record).unwrap();
        let decoded: Record = cdr2::from_le_bytes(&bytes).unwrap();
        assert_eq!(bytes, named_bytes);
        assert_eq!(decoded, record);

        let text = json::to_string(&record, false).unwrap();
        let named_text = json::to_string(&named_record, false).unwrap();
        let decoded: Record = json::from_str(&text).unwrap();
        assert_eq!(text, named_text);
        assert_eq!(decoded, record);
    }
}

#[test]
fn tuple_struct_type_info() {
    let info = <Point as TypeDescriptor>::TYPE_INFO;
    let members = <Point as TypeDescriptor>::MEMBER_INFO;
    let names: Vec<_> = members.iter().map(|member| member.name).collect();
    let member_ids: Vec<_> = members.iter().map(|member| member.member_id).collect();
    assert_eq!(info.name, "Point");
    assert_eq!(info.kind, TypeKind::Struct);
    assert_eq!(names, ["field0", "field1"]);
    assert_eq!(member_ids, [0, 1]);
}

#[test]
fn newtype_struct_transparency() {
    let bytes = cdr2::to_le_bytes(&Meters(2.5)).unwrap();
    let inner_bytes = cdr2::to_le_bytes(&2.5f64).unwrap();
    let decoded: Meters = cdr2::from_le_bytes(&bytes).unwrap();
    assert_eq!(bytes, inner_bytes);
    assert_eq!(decoded, Meters(2.5));
    assert_eq!(<Meters as TypeDescriptor>::TYPE_INFO.kind, TypeKind::F64);
}

#[test]
fn empty_tuple_struct() {
    let bytes = cdr2::to_le_bytes(&Nothing()).unwrap();
    let decoded: Nothing = cdr2::from_le_bytes(&bytes).unwrap();
    assert_eq!(decoded, Nothing());
    assert_eq!(
        <Nothing as TypeDescriptor>::TYPE_INFO.kind,
        TypeKind::Struct
    );
    assert!(<Nothing as TypeDescriptor>::MEMBER_INFO.is_empty());
}

#[test]
fn tuple_variant_named_parity() {
    for (shape, named_shape) in shapes().iter().zip(&named_shapes()) {
        let bytes = cdr2::to_le_bytes(shape).unwrap();
        let named_bytes = cdr2::to_le_bytes(named_shape).unwrap();
        assert_eq!(bytes, named_bytes);

        let text = json::to_string(shape, false).unwrap();
        let named_text = json::to_string(named_shape, false).unwrap();
        assert_eq!(text, named_text);
    }
}

#[test]
fn tuple_variant_roundtrip() {
    for shape in shapes() {
        let bytes = cdr2::to_le_bytes(&shape).unwrap();
        let decoded: Shape = cdr2::from_le_bytes(&bytes).unwrap();
        assert_eq!(decoded, shape);

        let text = json::to_string(&shape, false).unwrap();
        let decoded: Shape = json::from_str(&text).unwrap();
        assert_eq!(decoded, shape);

        let value = json::to_value(&shape).unwrap();
        let decoded: Shape = json::from_value(value).unwrap();
        assert_eq!(decoded, shape);
    }
}

#[test]
fn tuple_variant_type_info() {
    let members = <Shape as TypeDescriptor>::MEMBER_INFO;
    let names: Vec<_> = members.iter().map(|member| member.name).collect();
    let member_ids: Vec<_> = members.iter().map(|member| member.member_id).collect();
    assert_eq!(names, ["Pair", "Single", "Hollow"]);
    assert_eq!(member_ids, [2, 3, 4]);
    assert_eq!(members[0].type_info.name, "Shape_Pair");
    assert_eq!(members[0].type_info.kind, TypeKind::Struct);
    assert_eq!(members[1].type_info.kind, TypeKind::U8);
    assert_eq!(members[2].type_info.name, "Shape_Hollow");
}
