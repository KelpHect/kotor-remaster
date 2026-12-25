//! The declarations of the actions of both games.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_script::{Action, Constant, Kind, signatures};

#[test]
fn numbers_lead_to_the_declared_actions() {
    let k1 = signatures(Game::K1);
    let k2 = signatures(Game::K2);
    assert_eq!((k1.len(), k2.len()), (772, 877));
    for (number, k1_action, k2_action) in [
        (0, Action::Random, Action::Random),
        (32, Action::ActionEquipItem, Action::ActionEquipItem),
        (77, Action::abs, Action::abs),
        (767, Action::SetAvailableNPCId, Action::SetAvailableNPCId),
        (768, Action::IsMoviePlaying, Action::GetScriptParameter),
        (771, Action::YavinHackCloseDoor, Action::GetItemComponent),
    ] {
        assert_eq!((k1[number].action, k2[number].action), (k1_action, k2_action), "number {number}");
    }
    assert_eq!(k2[805].action, Action::IsMoviePlaying);
    assert_eq!(k2[876].action, Action::RebuildPartyTable);
}

#[test]
fn k2_adds_arguments_at_the_end() {
    let shared = signatures(Game::K1).iter().zip(signatures(Game::K2)).take(768);
    let mut longer = Vec::new();
    for (number, (k1, k2)) in shared.enumerate() {
        assert_eq!((k1.action, k1.result), (k2.action, k2.result), "number {number}");
        assert!(k2.parameters.starts_with(k1.parameters), "number {number}");
        if k2.parameters.len() > k1.parameters.len() {
            longer.push(number);
        }
    }
    assert_eq!(longer, [31, 82, 133, 201, 204, 241, 320, 354, 428, 429, 671, 712, 733]);
}

#[test]
fn a_declaration_has_types_and_fixed_values() {
    let create = signatures(Game::K2)[31];
    assert_eq!(create.result, Some(Kind::Object));
    let parameters: Vec<_> = create.parameters.iter().map(|parameter| (parameter.kind, parameter.default)).collect();
    let expected = [
        (Kind::String, None),
        (Kind::Object, Some(Constant::Object(ObjectId::SELF))),
        (Kind::Int, Some(Constant::Int(1))),
        (Kind::Int, Some(Constant::Int(0))),
    ];
    assert_eq!(parameters, expected);
    assert_eq!(signatures(Game::K1)[1].result, None);
    assert_eq!(Action::SWMG_GetLastEvent.name(), "SWMG_GetLastEvent");
}
