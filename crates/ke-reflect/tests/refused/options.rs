use ke_reflect::Reflect;

#[derive(Reflect)]
struct Unknown {
    #[reflect(units = "m")] //~ `units` isn't an option of a field; the options are unit, range, default, since and rebuilt
    height: f32,
}

#[derive(Reflect)]
#[reflect(volume)] //~ `volume` isn't an option of a type
struct UnknownOfType;

#[derive(Reflect)]
struct OpenEnd {
    #[reflect(range = 0..10)] //~ `range` needs a range that names its largest value, such as 0..=100
    count: u8,
}

#[derive(Reflect)]
struct RebuiltAndMore {
    #[reflect(rebuilt, default = 5)] //~ a field that is rebuilt on loading isn't stored and has no other options
    count: u8,
}

#[derive(Reflect)]
struct WrongDefault {
    #[reflect(default = "five")] //~ mismatched types
    count: u8,
}

fn main() {}
