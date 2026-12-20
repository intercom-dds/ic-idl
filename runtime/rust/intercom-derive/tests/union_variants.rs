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
enum UserAction {
    LogIn {
        username: String,
        session_timeout: u64,
    },
    SelectProduct {
        product_id: u32,
        quantity: u16,
    },
    #[default]
    LogOut,
}

#[derive(Debug, Default, PartialEq, Marshal)]
struct LogIn {
    username: String,
    session_timeout: u64,
}

#[derive(Debug, Default, PartialEq, Marshal)]
struct SelectProduct {
    product_id: u32,
    quantity: u16,
}

#[derive(Debug, Default, PartialEq, Marshal)]
enum NewtypeUserAction {
    LogIn(LogIn),
    SelectProduct(SelectProduct),
    #[default]
    LogOut,
}

fn user_actions() -> [UserAction; 3] {
    [
        UserAction::LogIn {
            username: "idar".to_string(),
            session_timeout: 3600,
        },
        UserAction::SelectProduct {
            product_id: 42,
            quantity: 7,
        },
        UserAction::LogOut,
    ]
}

fn newtype_user_actions() -> [NewtypeUserAction; 3] {
    [
        NewtypeUserAction::LogIn(LogIn {
            username: "idar".to_string(),
            session_timeout: 3600,
        }),
        NewtypeUserAction::SelectProduct(SelectProduct {
            product_id: 42,
            quantity: 7,
        }),
        NewtypeUserAction::LogOut,
    ]
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(final)]
enum FinalAction {
    Move {
        x: i32,
        y: i64,
    },
    #[default]
    Stop,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(final)]
struct FinalMove {
    x: i32,
    y: i64,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(final)]
enum NewtypeFinalAction {
    Move(FinalMove),
    #[default]
    Stop,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(mutable)]
enum Event {
    Update {
        #[cts(id = 5)]
        id: u32,
        #[cts(name = "label")]
        title: String,
        note: Option<String>,
        #[cts(non_serialized)]
        cached: u32,
    },
    #[default]
    Idle,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(mutable)]
struct Update {
    #[cts(id = 5)]
    id: u32,
    #[cts(name = "label")]
    title: String,
    note: Option<String>,
    #[cts(non_serialized)]
    cached: u32,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(mutable)]
enum NewtypeEvent {
    Update(Update),
    #[default]
    Idle,
}

#[derive(Debug, Default, PartialEq, Marshal)]
enum Mixed {
    #[default]
    Empty,
    Named {
        state: u8,
        ar: u16,
        value: u32,
        disc: u64,
        v: String,
    },
    Tuple(u32),
    Braces {},
}

#[allow(non_camel_case_types)]
#[derive(Debug, Default, PartialEq, Marshal)]
enum Suffixed {
    #[default]
    Empty,
    Data {
        id: u32,
    },
    Data_Ref {
        id: u32,
    },
    Data_Owned {
        id: u32,
    },
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Default, PartialEq, Marshal)]
enum Packet {
    #[default]
    Empty,
    Data {
        bytes: [u8; 64],
        names: [[String; 2]; 40],
    },
    Raw([u16; 48]),
}

fn mixed() -> [Mixed; 4] {
    [
        Mixed::Empty,
        Mixed::Named {
            state: 1,
            ar: 2,
            value: 3,
            disc: 4,
            v: "five".to_string(),
        },
        Mixed::Tuple(6),
        Mixed::Braces {},
    ]
}

#[test]
fn cdr2_newtype_parity() {
    for (action, newtype_action) in user_actions().iter().zip(&newtype_user_actions()) {
        let bytes = cdr2::to_le_bytes(action).unwrap();
        let newtype_bytes = cdr2::to_le_bytes(newtype_action).unwrap();
        assert_eq!(bytes, newtype_bytes);
    }
}

#[test]
fn json_newtype_parity() {
    for (action, newtype_action) in user_actions().iter().zip(&newtype_user_actions()) {
        let text = json::to_string(action, false).unwrap();
        let newtype_text = json::to_string(newtype_action, false).unwrap();
        assert_eq!(text, newtype_text);
    }
}

#[test]
fn cdr2_roundtrip() {
    for action in user_actions() {
        let bytes = cdr2::to_le_bytes(&action).unwrap();
        let decoded: UserAction = cdr2::from_le_bytes(&bytes).unwrap();
        assert_eq!(decoded, action);
    }
}

#[test]
fn json_roundtrip() {
    for action in user_actions() {
        let text = json::to_string(&action, false).unwrap();
        let decoded: UserAction = json::from_str(&text).unwrap();
        assert_eq!(decoded, action);
    }
}

#[test]
fn value_roundtrip() {
    for action in user_actions() {
        let value = json::to_value(&action).unwrap();
        let decoded: UserAction = json::from_value(value).unwrap();
        assert_eq!(decoded, action);
    }

    for mixed in mixed() {
        let value = json::to_value(&mixed).unwrap();
        let decoded: Mixed = json::from_value(value).unwrap();
        assert_eq!(decoded, mixed);
    }
}

#[test]
fn final_newtype_parity() {
    let action = FinalAction::Move { x: -1, y: 2 };
    let newtype_action = NewtypeFinalAction::Move(FinalMove { x: -1, y: 2 });

    let bytes = cdr2::to_le_bytes(&action).unwrap();
    let newtype_bytes = cdr2::to_le_bytes(&newtype_action).unwrap();
    let decoded: FinalAction = cdr2::from_le_bytes(&bytes).unwrap();
    assert_eq!(bytes, newtype_bytes);
    assert_eq!(decoded, action);
}

#[test]
fn mutable_newtype_parity() {
    for note in [None, Some("note".to_string())] {
        let event = Event::Update {
            id: 9,
            title: "title".to_string(),
            note: note.clone(),
            cached: 0,
        };
        let newtype_event = NewtypeEvent::Update(Update {
            id: 9,
            title: "title".to_string(),
            note,
            cached: 0,
        });

        let bytes = cdr2::to_le_bytes(&event).unwrap();
        let newtype_bytes = cdr2::to_le_bytes(&newtype_event).unwrap();
        let decoded: Event = cdr2::from_le_bytes(&bytes).unwrap();
        assert_eq!(bytes, newtype_bytes);
        assert_eq!(decoded, event);

        let text = json::to_string(&event, false).unwrap();
        let newtype_text = json::to_string(&newtype_event, false).unwrap();
        let decoded: Event = json::from_str(&text).unwrap();
        assert_eq!(text, newtype_text);
        assert_eq!(decoded, event);
    }
}

#[test]
fn non_serialized_field() {
    let event = Event::Update {
        id: 9,
        title: "title".to_string(),
        note: None,
        cached: 123,
    };

    let bytes = cdr2::to_le_bytes(&event).unwrap();
    let decoded: Event = cdr2::from_le_bytes(&bytes).unwrap();
    assert_eq!(
        decoded,
        Event::Update {
            id: 9,
            title: "title".to_string(),
            note: None,
            cached: 0,
        }
    );
}

#[test]
fn mixed_roundtrip() {
    for value in mixed() {
        let bytes = cdr2::to_le_bytes(&value).unwrap();
        let decoded: Mixed = cdr2::from_le_bytes(&bytes).unwrap();
        assert_eq!(decoded, value);

        let text = json::to_string(&value, false).unwrap();
        let decoded: Mixed = json::from_str(&text).unwrap();
        assert_eq!(decoded, value);
    }
}

#[test]
fn suffixed_variant_names() {
    let values = [
        Suffixed::Empty,
        Suffixed::Data { id: 1 },
        Suffixed::Data_Ref { id: 2 },
        Suffixed::Data_Owned { id: 3 },
    ];

    for value in values {
        let bytes = cdr2::to_le_bytes(&value).unwrap();
        let decoded: Suffixed = cdr2::from_le_bytes(&bytes).unwrap();
        assert_eq!(decoded, value);
    }
}

#[test]
fn large_array_fields() {
    let values = [
        Packet::Empty,
        Packet::Data {
            bytes: [7; 64],
            names: std::array::from_fn(|i| [i.to_string(), "name".to_string()]),
        },
        Packet::Raw([9; 48]),
    ];

    for value in values {
        let bytes = cdr2::to_le_bytes(&value).unwrap();
        let decoded: Packet = cdr2::from_le_bytes(&bytes).unwrap();
        assert_eq!(decoded, value);

        let text = json::to_string(&value, false).unwrap();
        let decoded: Packet = json::from_str(&text).unwrap();
        assert_eq!(decoded, value);
    }
}

#[test]
fn mixed_variant_discs() {
    let discs: Vec<_> = mixed().iter().map(Mixed::disc).collect();
    assert_eq!(discs, [0, 1, 2, 3]);
}

#[test]
fn variant_struct_type_info() {
    let members = <UserAction as TypeDescriptor>::MEMBER_INFO;
    assert_eq!(members.len(), 2);
    assert_eq!(members[0].name, "LogIn");
    assert_eq!(members[0].member_id, 1);
    assert_eq!(members[0].type_info.name, "UserAction_LogIn");
    assert_eq!(members[0].type_info.kind, TypeKind::Struct);
    assert!(members[0].type_info.is_appendable());

    assert_eq!(members[1].name, "SelectProduct");
    assert_eq!(members[1].member_id, 2);
    assert_eq!(members[1].type_info.name, "UserAction_SelectProduct");
    assert_eq!(members[1].type_info.kind, TypeKind::Struct);
    assert!(members[1].type_info.is_appendable());
}

#[test]
fn variant_struct_extensibility() {
    let final_members = <FinalAction as TypeDescriptor>::MEMBER_INFO;
    let mutable_members = <Event as TypeDescriptor>::MEMBER_INFO;
    assert!(final_members[0].type_info.is_final());
    assert!(mutable_members[0].type_info.is_mutable());
}

#[test]
fn mixed_variant_member_ids() {
    let member_ids: Vec<_> = <Mixed as TypeDescriptor>::MEMBER_INFO
        .iter()
        .map(|member| member.member_id)
        .collect();
    assert_eq!(member_ids, [2, 3, 4]);
}
