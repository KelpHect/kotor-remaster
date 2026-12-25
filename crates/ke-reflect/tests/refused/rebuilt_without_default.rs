use ke_reflect::Reflect;

struct Handle;

#[derive(Reflect)]
struct Creature {
    hit_points: i32,
    #[reflect(rebuilt)]
    model: Handle, //~ `Handle: Default` is not satisfied
}

fn main() {}
